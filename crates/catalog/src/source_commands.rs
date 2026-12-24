//! Current source-owned command components; never reuse an old rank curve or
//! treat a commandable actor's separate actions as an automatic rotation.
use crate::{source_actors::Inputs, source_skills::SourceGem};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn near(a: f64, b: f64) -> bool {
    a.is_finite() && b.is_finite() && (a - b).abs() <= 1e-5 * a.abs().max(1.)
}
fn finite(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}
fn has(v: &Value, tag: &str) -> bool {
    v.as_array().is_some_and(|xs| xs.iter().any(|x| x == tag))
}
fn stat_has(stats: &[Value], id: &str) -> bool {
    stats.iter().any(|s| s["id"] == id)
}

fn exact_spell(
    raw: &Value,
    export: &Value,
    ranks: &Value,
    constant: f64,
) -> Option<(String, BTreeMap<String, Value>)> {
    let stats = raw["static"]["stats"].as_array()?;
    let first = stats.first()?["id"].as_str()?;
    let (prefix, ty) = first.split_once("_minimum_base_")?;
    if !matches!(prefix, "spell" | "secondary") {
        return None;
    }
    let element = ty.strip_suffix("_damage")?;
    if !matches!(
        element,
        "physical" | "cold" | "fire" | "lightning" | "chaos"
    ) {
        return None;
    }
    let expected = [
        first.to_owned(),
        format!("{prefix}_maximum_base_{element}_damage"),
    ];
    let mut coefficients = [0.; 2];
    for (j, id) in expected.iter().enumerate() {
        let s = stats.get(j)?;
        if s["id"] != *id
            || s["interpolation"] != 3
            || s["interpolation_base"] != "DamageValue"
            || export["stats"][j] != *id
        {
            return None;
        }
        coefficients[j] = finite(&s["float_value"])?;
    }
    let base = finite(&raw["base_effectiveness"])?;
    let inc = finite(&raw["incremental_effectiveness"])?;
    let delta = finite(&raw["damage_incremental_effectiveness"])?;
    for (n, key) in [
        (base, "baseEffectiveness"),
        (inc, "incrementalEffectiveness"),
        (delta, "damageIncrementalEffectiveness"),
    ] {
        if n < 0. || !near(n, export.get(key).and_then(finite).unwrap_or(0.)) {
            return None;
        }
    }
    let curve = |level: f64| -> Option<[f64; 2]> {
        let x = constant * base * (1. + inc * (level - 1.)) * (1. + delta).powf(level - 1.);
        let y = coefficients.map(|c| (x * c).round());
        (y[0] >= 0. && y[1] > 0. && y[0] <= y[1] && y[1].is_finite()).then_some(y)
    };
    let rank_levels = ranks.as_object()?;
    let highest = rank_levels
        .values()
        .try_fold(0_f64, |max, v| Some(max.max(finite(&v["actorLevel"])?)))?;
    let rows = export["levels"].as_array()?;
    if rows.is_empty() {
        return None;
    }
    // Type 3 exports the coefficient, type 1 exports resolved values.
    // Validate the formula exactly in the actor-level domain actually used.
    // Synthetic extrapolated source rows above this domain can contain
    // floating-point rounding differences; those still require exact
    // raw/export agreement, but are never used as calculated actor levels.
    for (i, row) in rows.iter().enumerate() {
        let r = &raw["per_level"][(i + 1).to_string()];
        let l = finite(&row["actorLevel"])?;
        if !near(
            l,
            finite(&r["actor_level"]).or_else(|| finite(&raw["static"]["actor_level"]))?,
        ) {
            return None;
        }
        let expected = curve(l)?;
        for (j, expected_value) in expected.iter().enumerate() {
            let actual = finite(&r["stats"][j]["value"]).or_else(|| finite(&stats[j]["value"]))?;
            if l <= highest && actual != *expected_value {
                return None;
            }
            if l > highest && !near(actual, *expected_value) {
                return None;
            }
            let key = (j + 1).to_string();
            let matches = match row["statInterpolation"][j].as_u64()? {
                1 => finite(&row[&key])? == actual,
                3 => near(finite(&row[&key])?, coefficients[j]),
                _ => false,
            };
            if !matches {
                return None;
            }
        }
    }
    let mut result = BTreeMap::new();
    for (rank, v) in rank_levels {
        result.insert(rank.clone(), json!(curve(finite(&v["actorLevel"])?)?));
    }
    Some((element.into(), result))
}
fn exact_weapon(
    raw: &Value,
    export: &Value,
    action: &Value,
    basic: &Value,
    actor: &str,
) -> Option<(String, BTreeMap<String, Value>)> {
    if basic["actor"] != actor || basic["attack"] != true || basic["element"] != "physical" {
        return None;
    }
    let stats = raw["static"]["stats"].as_array()?;
    let coefficient = finite(&raw["static"]["damage_multiplier"])?;
    if coefficient <= 0.
        || raw["per_level"]
            .as_object()?
            .values()
            .any(|v| v.get("damage_multiplier").is_some())
    {
        return None;
    }
    let rows = export["levels"].as_array()?;
    if rows.is_empty()
        || !rows.iter().enumerate().all(|(j, r)| {
            finite(&r["baseMultiplier"])
                .or_else(|| finite(&action["levels"][j]["baseMultiplier"]))
                .is_some_and(|n| near(n, coefficient / 100.))
        })
    {
        return None;
    }
    let conversion = stats
        .iter()
        .filter(|s| s["id"].as_str().is_some_and(|id| id.contains("convert_to")))
        .collect::<Vec<_>>();
    let element = match conversion.as_slice() {
        [] => "physical",
        [s] if s["type"] == "constant" && s["value"] == 100 => {
            let id = s["id"].as_str()?;
            id.strip_prefix("active_skill_base_physical_damage_%_to_convert_to_")
                .filter(|e| matches!(*e, "fire" | "cold" | "lightning" | "chaos"))?
        }
        _ => return None,
    };
    let mut result = BTreeMap::new();
    for (rank, bounds) in basic["levels"].as_object()? {
        result.insert(
            rank.clone(),
            json!([
                finite(&bounds[0])? * coefficient / 100.,
                finite(&bounds[1])? * coefficient / 100.
            ]),
        );
    }
    Some((element.into(), result))
}

/// Reuse the same source-checked component curve for an independently
/// validated command owner. The caller must prove wrapper and child identity.
pub(crate) fn project_command(
    i: Inputs<'_>,
    constant: f64,
    owner: &Value,
    basic: &Value,
    actor: &str,
    wrapper: &str,
    id: &str,
) -> Option<Value> {
    let grant = owner["grant"].as_str()?;
    let raw = &i.raw_skills[id];
    let export = &i.actor_actions[id];
    let types = &raw["active_skill"]["types"];
    // Some explicitly described spell damage components are emitted
    // by a ground effect, not a direct Hit-tagged action. They may
    // contribute a base damage reference, never a hit/use rate.
    if !has(types, "Hit") && !has(types, "Spell") {
        return None;
    }
    let cast = finite(&raw["cast_time"])?;
    if !near(cast / 1000., finite(&export["castTime"])?) {
        return None;
    }
    let cd = finite(&raw["static"]["cooldown"]);
    let uses = raw["static"]["stored_uses"].as_u64();
    if cd.is_some_and(|v| v < 0.)
        || uses == Some(0)
        || !export["levels"].as_array()?.iter().all(|r| {
            let matching_cd = match (finite(&r["cooldown"]), cd) {
                (Some(a), Some(b)) => near(a, b / 1000.),
                (None, None) => r["cooldown"].is_null(),
                _ => false,
            };
            matching_cd
                && r["storedUses"].as_u64() == uses
                && (uses.is_some() || r["storedUses"].is_null())
        })
    {
        return None;
    }
    let rank_bases = &owner["source"]["baseDefence"]["rankBases"];
    let sets = raw["stat_sets"].as_array()?;
    let exp_sets = export["statSets"].as_array()?;
    if sets.len() != exp_sets.len() {
        return None;
    }
    let mut parts = Vec::new();
    for (s, e) in sets.iter().zip(exp_sets) {
        let Some(stats) = s["static"]["stats"].as_array() else {
            continue;
        };
        if !stat_has(stats, "is_commandable_skill")
            || stat_has(stats, "display_statset_no_hit_damage")
        {
            continue;
        }
        let Some((element, levels)) = (if has(types, "Attack") {
            exact_weapon(s, e, export, basic, actor)
        } else {
            exact_spell(s, e, rank_bases, constant)
        }) else {
            continue;
        };
        let label = s["label_text"]
            .as_str()
            .or_else(|| export["name"].as_str())?;
        parts.push(json!({"id":s["id"],"name":label,"element":element,"levels":levels,"requiresFreeze":has(types,"SkillConsumesFreeze")}));
    }
    if parts.is_empty() {
        return None;
    }
    Some(
        json!({"schema":1,"grant":grant,"actor":actor,"command":wrapper,"action":id,"name":export["name"],"description":raw["active_skill"]["description"],"actionMs":cast,"cooldownMs":cd,"storedUses":uses,"parts":parts}),
    )
}

/// Only a single released summon + a single command wrapper + a single
/// commandable action from the exact owned actor can prove this association.
/// Multiple possible actions (e.g. Djinn) require explicit ownership evidence.
pub fn apply(
    gems: &mut BTreeMap<String, SourceGem>,
    i: Inputs<'_>,
    game_constants: &Value,
) -> Result<usize, String> {
    let constant = finite(&game_constants["SkillDamageBaseEffectiveness"])
        .filter(|n| *n > 0.)
        .ok_or("Missing source skill damage constant.")?;
    let mut count = 0;
    for gem in gems.values_mut() {
        if gem.detail["state"] != "released" {
            continue;
        }
        let derive = (|| -> Option<Value> {
            let owners = gem.detail["sourceMinionActors"]["actors"].as_object()?;
            if owners.len() != 1 {
                return None;
            }
            let (actor, owner) = owners.iter().next()?;
            let effects = gem.detail["effects"].as_array()?;
            let wrappers = effects
                .iter()
                .filter_map(|e| {
                    let id = e["id"].as_str()?;
                    has(
                        &i.raw_skills[id]["active_skill"]["types"],
                        "CommandsMinions",
                    )
                    .then_some(id)
                })
                .collect::<Vec<_>>();
            let [wrapper] = wrappers.as_slice() else {
                return None;
            };
            let wrapper_stats =
                i.raw_skills[*wrapper]["stat_sets"][0]["static"]["stats"].as_array()?;
            if !stat_has(wrapper_stats, "base_deal_no_damage")
                || !stat_has(wrapper_stats, "skill_is_command")
            {
                return None;
            }
            let actions = owner["source"]["actions"]
                .as_array()?
                .iter()
                .filter(|a| {
                    a["statSets"].as_array().is_some_and(|sets| {
                        sets.iter().any(|s| {
                            s["static"]["stats"]
                                .as_array()
                                .is_some_and(|stats| stat_has(stats, "is_commandable_skill"))
                        })
                    })
                })
                .collect::<Vec<_>>();
            let [action] = actions.as_slice() else {
                return None;
            };
            let id = action["id"].as_str()?;
            project_command(
                i,
                constant,
                owner,
                &gem.detail["sourceMinionBasic"],
                actor,
                wrapper,
                id,
            )
        })();
        if let Some(row) = derive {
            gem.detail["sourceMinionCommands"] = row;
            count += 1;
        }
    }
    Ok(count)
}

pub fn apply_contract(
    gems: &mut BTreeMap<String, SourceGem>,
    i: Inputs<'_>,
    constants: &Value,
    monsters: &Value,
) -> Result<usize, String> {
    let count = crate::source_actor_rules::apply_current_contract(gems, i, constants, monsters)?;
    if apply(gems, i, constants)? == 0 {
        return Err("No current command hit projections.".into());
    }
    Ok(count)
}

/// New source contract retains the raw/export-verified player-minion base
/// critical damage bonus. Older immutable command contracts never acquire a
/// value retroactively. Monster and player-minion intrinsic bonuses are
/// additive in the PoB2 calculation (CalcPerform.lua v0.26.0).
pub fn apply_scaled_contract(
    gems: &mut BTreeMap<String, SourceGem>,
    i: Inputs<'_>,
    constants: &Value,
    monsters: &Value,
    character_constants: &Value,
) -> Result<usize, String> {
    let count = apply_contract(gems, i, constants, monsters)?;
    let key = "base_critical_hit_damage_bonus";
    let mut bonus = 0.;
    for (raw, export) in [
        ("monster", "monsterConstants"),
        ("player_minion_intrinsic", "playerMinionIntrinsicStats"),
    ] {
        let r = finite(&character_constants[raw][key])
            .filter(|n| (0. ..=10000.).contains(n))
            .ok_or("Missing source minion critical damage bonus.")?;
        let e =
            finite(&i.misc[export][key]).ok_or("Missing exported minion critical damage bonus.")?;
        if r != e {
            return Err("Current raw/exported minion critical damage bonus disagrees.".into());
        }
        bonus += r;
    }
    if !(0. ..=10000.).contains(&bonus) {
        return Err("Invalid combined minion critical damage bonus.".into());
    }
    for gem in gems.values_mut() {
        if let Some(actors) = gem
            .detail
            .get_mut("sourceMinionActors")
            .and_then(Value::as_object_mut)
        {
            actors.insert("baseCritBonus".into(), json!(bonus));
        }
    }
    Ok(count)
}
