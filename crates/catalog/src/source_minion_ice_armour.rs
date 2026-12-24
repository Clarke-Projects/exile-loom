//! Ice Armour: a verified defensive utility and reactive cold damage reference.
//! The buff recipient, incoming hits, crit, overlap and modifier ownership
//! are deliberately not presumed to be the Frost Mage's ordinary spell hit.
use crate::{source_actors::Inputs, source_skills::SourceGem};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const ACTOR: &str = "RaisedSkeletonFrostMage";
const NATIVE: &str = "Metadata/Monsters/Skeletons/PlayerSummoned/SkeletonFrostMagePlayerSummoned";
const GRANT: &str = "SummonSkeletalFrostMagesPlayer";
const COMMAND: &str = "CommandSkeletalFrostMagePlayer";
const ACTION: &str = "IceArmourSkeletonMageMinion";
const BASIC: &str = "FrostBoltSkeletonMageMinion";

fn near(a: f64, b: f64) -> bool {
    a.is_finite() && b.is_finite() && (a - b).abs() <= 1e-5 * a.abs().max(1.)
}
fn finite(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}
fn has(v: &Value, tag: &str) -> bool {
    v.as_array().is_some_and(|a| a.iter().any(|v| v == tag))
}
fn stat(r: &Value, e: &Value, id: &str) -> Option<i64> {
    let mut rs = r["stats"].as_array()?.iter().filter(|x| x["id"] == id);
    let s = rs.next()?;
    if s["type"] != "constant" || rs.next().is_some() {
        return None;
    }
    let n = s["value"].as_i64()?;
    let mut xs = e["constantStats"].as_array()?.iter().filter(|x| x[0] == id);
    if xs.next()?[1].as_i64()? != n || xs.next().is_some() {
        return None;
    }
    Some(n)
}
fn flag(r: &Value, e: &Value, id: &str) -> bool {
    r["stats"].as_array().is_some_and(|a| {
        a.iter()
            .filter(|x| x["id"] == id && x["type"] == "implicit" && x["value"] == 1)
            .count()
            == 1
    }) && e["stats"]
        .as_array()
        .is_some_and(|a| a.iter().filter(|v| *v == id).count() == 1)
}
fn checked(
    i: Inputs<'_>,
    monsters: &Value,
    wrappers: &Value,
    game: &Value,
    detail: &Value,
) -> Option<Value> {
    if detail["state"] != "released"
        || [GRANT, COMMAND].iter().any(|id| {
            detail["effects"]
                .as_array()
                .is_none_or(|a| a.iter().filter(|e| e["id"] == *id).count() != 1)
        })
    {
        return None;
    }
    let owner = &detail["sourceMinionActors"]["actors"][ACTOR];
    if owner["grant"] != GRANT
        || owner["source"]["nativeId"] != NATIVE
        || detail["sourceMinionBasic"]["actor"] != ACTOR
        || detail["sourceMinionBasic"]["action"] != BASIC
        || monsters[NATIVE]["granted_effects"] != json!([BASIC, ACTION])
        || i.actors[ACTOR]["skillList"] != monsters[NATIVE]["granted_effects"]
    {
        return None;
    }
    let mut child = owner["source"]["actions"]
        .as_array()?
        .iter()
        .filter(|x| x["id"] == ACTION);
    child.next()?;
    if child.next().is_some() {
        return None;
    }
    let wrapper = &i.raw_skills[COMMAND];
    let [wr] = wrapper["stat_sets"].as_array()?.as_slice() else {
        return None;
    };
    let [we] = wrappers[COMMAND]["statSets"].as_array()?.as_slice() else {
        return None;
    };
    if !has(&wrapper["active_skill"]["types"], "CommandsMinions")
        || !["skill_is_command", "base_deal_no_damage"]
            .iter()
            .all(|id| flag(&wr["static"], we, id))
    {
        return None;
    }
    let raw = &i.raw_skills[ACTION];
    let exported = &i.actor_actions[ACTION];
    let tags = &raw["active_skill"]["types"];
    if !["Buff", "Area", "Duration", "Minion", "Spell"]
        .iter()
        .all(|t| has(tags, t))
        || has(tags, "Hit")
    {
        return None;
    }
    let [r] = raw["stat_sets"].as_array()?.as_slice() else {
        return None;
    };
    let [e] = exported["statSets"].as_array()?.as_slice() else {
        return None;
    };
    if !flag(&r["static"], e, "is_commandable_skill") {
        return None;
    }
    let radius = stat(&r["static"], e, "active_skill_base_area_of_effect_radius")?;
    let duration = stat(&r["static"], e, "base_skill_effect_duration")?;
    let reduction = stat(&r["static"], e, "rime_damage_taken_+%_final")?;
    if !(1..=10000).contains(&radius)
        || !(1..=1000000).contains(&duration)
        || !(-100..=0).contains(&reduction)
    {
        return None;
    }
    let cooldown = raw["static"]["cooldown"].as_u64()?;
    let uses = raw["static"]["stored_uses"].as_u64()?;
    let action_ms = raw["cast_time"].as_u64()?;
    if !near(action_ms as f64 / 1000., finite(&exported["castTime"])?)
        || cooldown == 0
        || uses == 0
        || !exported["levels"].as_array()?.iter().all(|v| {
            v["storedUses"] == uses
                && finite(&v["cooldown"]).is_some_and(|n| near(n, cooldown as f64 / 1000.))
        })
    {
        return None;
    }
    let constant = finite(&game["SkillDamageBaseEffectiveness"])?;
    if constant <= 0.
        || finite(&i.misc["gameConstants"]["SkillDamageBaseEffectiveness"])? != constant
    {
        return None;
    }
    let stats = r["static"]["stats"].as_array()?;
    let mut coeff = [0.; 2];
    for (j, id) in [
        "spell_minimum_added_cold_damage",
        "spell_maximum_added_cold_damage",
    ]
    .into_iter()
    .enumerate()
    {
        let s = stats.get(j)?;
        if s["id"] != id
            || s["interpolation"] != 3
            || s["interpolation_base"] != "DamageValue"
            || e["stats"][j] != id
        {
            return None;
        }
        coeff[j] = finite(&s["float_value"])?;
    }
    let base = finite(&r["base_effectiveness"])?;
    let inc = finite(&r["incremental_effectiveness"])?;
    let delta = finite(&r["damage_incremental_effectiveness"])?;
    for (n, key) in [
        (base, "baseEffectiveness"),
        (inc, "incrementalEffectiveness"),
        (delta, "damageIncrementalEffectiveness"),
    ] {
        if n < 0. || !near(n, finite(&e[key])?) {
            return None;
        }
    }
    let curve = |level: f64| -> Option<[f64; 2]> {
        let x = constant * base * (1. + inc * (level - 1.)) * (1. + delta).powf(level - 1.);
        let y = coeff.map(|v| (x * v).round());
        (y[0] >= 0. && y[1] > 0. && y[0] <= y[1] && y[1].is_finite()).then_some(y)
    };
    let ranks = owner["source"]["baseDefence"]["rankBases"].as_object()?;
    let highest = ranks
        .values()
        .try_fold(0_f64, |m, v| Some(m.max(finite(&v["actorLevel"])?)))?;
    let rows = e["levels"].as_array()?;
    if rows.is_empty() {
        return None;
    }
    for (j, row) in rows.iter().enumerate() {
        let rr = &r["per_level"][(j + 1).to_string()];
        let level = finite(&row["actorLevel"])?;
        if !near(level, finite(&rr["actor_level"])?) {
            return None;
        }
        let y = curve(level)?;
        for (k, v) in y.iter().enumerate() {
            let resolved = finite(&rr["stats"][k]["value"])?;
            if row["statInterpolation"][k] != 1
                || finite(&row[(k + 1).to_string()])? != resolved
                || (level <= highest && *v != resolved)
                || (level > highest && !near(*v, resolved))
            {
                return None;
            }
        }
    }
    let mut damage = BTreeMap::new();
    for (rank, v) in ranks {
        damage.insert(rank.clone(), json!(curve(finite(&v["actorLevel"])?)?));
    }
    Some(
        json!({"schema":1,"actor":ACTOR,"grant":GRANT,"command":COMMAND,"action":ACTION,"name":raw["active_skill"]["display_name"],
    "description":raw["active_skill"]["description"],"radiusDecimetres":radius,"durationMs":duration,"hitDamageTakenFinalPct":reduction,
    "actionMs":action_ms,"cooldownMs":cooldown,"storedUses":uses,"reactiveColdBase":damage}),
    )
}

pub fn apply(
    gems: &mut BTreeMap<String, SourceGem>,
    i: Inputs<'_>,
    monsters: &Value,
    wrappers: &Value,
    game: &Value,
) -> usize {
    let mut count = 0;
    for gem in gems.values_mut() {
        if let Some(obj) = gem.detail.as_object_mut() {
            obj.remove("sourceMinionIceArmour");
        }
        if let Some(row) = checked(i, monsters, wrappers, game, &gem.detail) {
            gem.detail["sourceMinionIceArmour"] = row;
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires verified raw and exported source archive"]
    fn actual_frost_mage_ice_armour_utility_and_reactive_curve() {
        let dir = std::path::PathBuf::from(std::env::var_os("EXILE_QA_RAGE_SOURCE").unwrap());
        let read = |n: &str| -> Value {
            serde_json::from_slice(&std::fs::read(dir.join(n)).unwrap()).unwrap()
        };
        let raw = read("skills.min.json");
        let actors = read("Minions.min.json");
        let actions = read("minion.min.json");
        let misc = read("Misc.min.json");
        let levels = read("level_scaling.min.json");
        let defaults = read("default_monster_stats.min.json");
        let game = read("game_constants.min.json");
        let character = read("character_constants.min.json");
        let monsters = read("monsters.min.json");
        let wrappers = read("act_int.min.json");
        let i = Inputs {
            raw_skills: &raw,
            actors: &actors,
            actor_actions: &actions,
            misc: &misc,
            level_scaling: &levels,
            default_monster_stats: &defaults,
        };
        let mut gems =
            crate::source_skills::normalize_gems(&read("skill_gems.min.json"), &raw).unwrap();
        crate::source_commands::apply_scaled_contract(&mut gems, i, &game, &monsters, &character)
            .unwrap();
        assert_eq!(apply(&mut gems, i, &monsters, &wrappers, &game), 1);
        let d = &gems["Metadata/Items/Gems/SkillGemSkeletalFrostMage"].detail;
        let r = &d["sourceMinionIceArmour"];
        assert_eq!(r["radiusDecimetres"], 40);
        assert_eq!(r["durationMs"], 4000);
        assert_eq!(r["hitDamageTakenFinalPct"], -40);
        assert_eq!(r["cooldownMs"], 6000);
        assert_eq!(r["reactiveColdBase"]["20"], json!([107., 160.]));
        assert!(d.get("sourceMinionCommands").is_none());
        let mut bad = actions.clone();
        bad[ACTION]["statSets"][0]["levels"][9]["1"] = json!(99);
        let invalid = Inputs {
            actor_actions: &bad,
            ..i
        };
        assert!(checked(invalid, &monsters, &wrappers, &game, d).is_none());
        let mut bad = d.clone();
        bad["sourceMinionBasic"]["actor"] = json!("RaisedSkeletonBrute");
        assert!(checked(i, &monsters, &wrappers, &game, &bad).is_none());
    }
}
