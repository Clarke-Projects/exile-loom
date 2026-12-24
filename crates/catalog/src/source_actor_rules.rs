//! Versioned actor ownership, action evidence and base defence inputs.
//! Exact identities are factual ID pairs, verified against the current raw
//! monster inventory and independent calculator export before use.
use crate::source_skills::SourceGem;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn number(v: &Value, name: &str) -> Result<f64, String> {
    v.as_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| format!("Missing exact current {name}."))
}
fn eq(a: f64, b: f64, label: &str) -> Result<f64, String> {
    if (a - b).abs() <= 1e-6 {
        Ok(a)
    } else {
        Err(format!("Current raw and projected {label} disagree."))
    }
}
/// Current contract extends, rather than silently changes, the v9 projection.
pub fn apply_current_contract(
    gems: &mut BTreeMap<String, SourceGem>,
    i: crate::source_actors::Inputs<'_>,
    game_constants: &Value,
    monsters: &Value,
) -> Result<usize, String> {
    let count = crate::source_actors::apply_current_basic_actions(gems, i, game_constants)?;
    if apply(gems, i, monsters)? == 0 {
        return Err("No checked current actor rules or base defences.".into());
    }
    Ok(count)
}

pub fn apply(
    gems: &mut BTreeMap<String, SourceGem>,
    i: crate::source_actors::Inputs<'_>,
    monsters: &Value,
) -> Result<usize, String> {
    let identities: Value = serde_json::from_str(include_str!("source-actor-identities.json"))
        .map_err(|e| e.to_string())?;
    let registry: Value =
        serde_json::from_str(include_str!("../../calc/src/minion-condition-actions.json"))
            .map_err(|e| e.to_string())?;
    let ids = identities["actors"]
        .as_object()
        .ok_or("Missing actor registry.")?;
    let levels = i.misc["minionLevelTable"]
        .as_array()
        .ok_or("Missing actor levels.")?;
    let mut rank_bases = BTreeMap::new();
    for (j, v) in levels.iter().enumerate() {
        let level = v
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or("Invalid actor level.")?;
        let key = (j + 1).to_string();
        if i.level_scaling["minion_gem_level"][&key]["minion_level"] != level {
            return Err("Raw actor level disagrees with generated rank curve.".into());
        }
        let raw = &i.default_monster_stats[level.to_string()];
        let compare = |raw_key: &str, curve: &str| {
            eq(
                number(&raw[raw_key], raw_key)?,
                number(&i.misc[curve][level as usize - 1], curve)?,
                raw_key,
            )
        };
        rank_bases.insert(key, json!({"actorLevel":level,"allyLife":compare("ally_life","monsterAllyLifeTable")?,"armour":compare("armour","monsterArmourTable")?,"evasion":compare("evasion","monsterEvasionTable")?}));
    }
    let base_cap = number(
        &i.misc["monsterConstants"]["base_maximum_all_resistances_%"],
        "monster base resistance cap",
    )?;
    let mut projected = BTreeMap::new();
    for (actor, native) in ids {
        let native = native.as_str().ok_or("Malformed exact native actor id.")?;
        let (Some(raw), Some(export)) = (monsters.get(native), i.actors.get(actor)) else {
            // A removed actor cannot contribute an old template to new source.
            continue;
        };
        if raw["granted_effects"] != export["skillList"] {
            return Err(format!(
                "Current exact actor {actor} skill ownership disagrees."
            ));
        }
        let life = eq(
            number(&raw["life_multiplier"], "actor life factor")? / 100.,
            number(&export["life"], "export life factor")?,
            "actor life factor",
        )?;
        let factor = |raw_key: &str, export_key: &str| {
            eq(
                number(&raw["base"][raw_key], raw_key)? / 100.,
                export
                    .get(export_key)
                    .map(|v| number(v, export_key))
                    .transpose()?
                    .unwrap_or(0.),
                raw_key,
            )
        };
        let armour = factor("armour", "armour")?;
        let evasion = factor("evasion", "evasion")?;
        let es = factor("energy_shield_from_life", "energyShield")?;
        let mut res = Vec::new();
        for element in ["fire", "cold", "lightning", "chaos"] {
            let tier = &raw["resistances"]["tiers"][element][0];
            let value = if tier["levels"] == json!([0])
                && tier["values"].as_array().is_some_and(|v| v.len() == 1)
            {
                Some(eq(
                    number(&tier["values"][0], element)?,
                    number(&export[format!("{element}Resist")], element)?,
                    element,
                )?)
            } else {
                // A future varying resistance curve needs its own rank logic.
                None
            };
            res.push(value);
        }
        let mut actions = Vec::new();
        for action in raw["granted_effects"]
            .as_array()
            .ok_or("Missing actor actions.")?
        {
            let id = action.as_str().ok_or("Invalid actor action ID.")?;
            let Some(skill) = i.raw_skills.get(id) else {
                continue;
            };
            let Some(calc) = i.actor_actions.get(id) else {
                continue;
            };
            let name = skill["active_skill"]["display_name"]
                .as_str()
                .ok_or("Missing action name.")?;
            // The calculator exporter may give a descriptive label to an
            // otherwise unnamed effect. Identity is the exact action ID, not
            // equality of display strings. Preserve both source labels.
            let exported_name = calc["name"]
                .as_str()
                .ok_or("Missing exported action label.")?;
            let mut sets = Vec::new();
            for set in skill["stat_sets"].as_array().into_iter().flatten() {
                // Retain original exact stat IDs and source descriptions, not
                // a guessed rank or numerical interpolation. Consumers may
                // only apply invariant or exactly matched rank entries.
                sets.push(json!({"id":set["id"],"label":set["label_text"],"static":set["static"],"perLevel":set["per_level"]}));
            }
            actions.push(json!({"id":id,"name":name,"exportedName":exported_name,"types":skill["active_skill"]["types"],"description":skill["active_skill"]["description"],"statSets":sets}));
        }
        projected.insert(actor.as_str(),json!({"nativeId":native,"actor":actor,"name":raw["name"],"objectStats":raw["object_stats"],"weaponType":raw["main_hand_item_class"],"actions":actions,"baseDefence":{"lifeFactor":life,"armourFactor":armour,"evasionFactor":evasion,"lifeToEs":es,"resistances":res,"baseResistanceCap":base_cap,"rankBases":rank_bases}}));
    }
    let mut count = 0;
    for gem in gems.values_mut() {
        if gem.detail["state"] != "released" {
            continue;
        }
        let mut actors = BTreeMap::new();
        for effect in gem.detail["effects"].as_array().into_iter().flatten() {
            let Some(grant) = effect["id"].as_str() else {
                continue;
            };
            for id in registry["grants"][grant]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if let Some(actor) = projected.get(id) {
                    actors.insert(id, json!({"grant":grant,"source":actor}));
                }
            }
        }
        if !actors.is_empty() {
            gem.detail["sourceMinionActors"] = json!({"schema":1,"actors":actors});
            count += 1;
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    #[test]
    #[ignore = "requires independently acquired current official source archive"]
    fn exact_current_actor_rule_and_defence_inputs() {
        let root = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_ARCHIVE").unwrap());
        let bytes = std::fs::read(root.join("manifest.json")).unwrap();
        let m: Value = serde_json::from_slice(&bytes).unwrap();
        let v = m["gameVersion"].as_str().unwrap();
        let h = format!("{:x}", Sha256::digest(&bytes));
        let source = patches::source_tables::open_verified_source(
            &root,
            v,
            m["archive"]["sha256"].as_str().unwrap(),
            &h,
        )
        .unwrap();
        let t = |k: &str| &source.tables[k];
        let mut gems =
            crate::source_skills::normalize_gems(t("skill_gems.min.json"), t("skills.min.json"))
                .unwrap();
        let inputs = crate::source_actors::Inputs {
            raw_skills: t("skills.min.json"),
            actors: t("calculator/Minions.min.json"),
            actor_actions: t("calculator/Skills/minion.min.json"),
            misc: t("calculator/Misc.min.json"),
            level_scaling: t("level_scaling.min.json"),
            default_monster_stats: t("default_monster_stats.min.json"),
        };
        let count = apply(&mut gems, inputs, t("monsters.min.json")).unwrap();
        assert!(count >= 20, "{count} gem rows");
        let actor = |id: &str, actor: &str| {
            gems[id].detail["sourceMinionActors"]["actors"][actor]["source"].clone()
        };
        let brute = actor(
            "Metadata/Items/Gems/SkillGemSkeletalBrute",
            "RaisedSkeletonBrute",
        );
        assert_eq!(
            brute["objectStats"]["active_skill_hit_damage_stun_multiplier_+%_final"],
            50
        );
        assert_eq!(brute["baseDefence"]["rankBases"]["20"]["actorLevel"], 40);
        assert_eq!(brute["baseDefence"]["rankBases"]["20"]["allyLife"], 2490.);
        assert_eq!(brute["baseDefence"]["lifeFactor"], 1.2);
        assert_eq!(brute["baseDefence"]["armourFactor"], 0.7);
        let frost = actor(
            "Metadata/Items/Gems/SkillGemSkeletalFrostMage",
            "RaisedSkeletonFrostMage",
        );
        assert_eq!(frost["baseDefence"]["lifeToEs"], 0.15);
        assert_eq!(frost["baseDefence"]["resistances"][1], 50.);
        assert_eq!(frost["actions"][0]["id"], "FrostBoltSkeletonMageMinion");
        assert_eq!(
            frost["actions"][0]["statSets"][0]["static"]["stat_text"]["active_skill_hit_damage_freeze_multiplier_+%_final"],
            "100% more [Freeze|Freeze] Buildup"
        );
        let storm = actor(
            "Metadata/Items/Gems/SkillGemSkeletalStormMage",
            "RaisedSkeletonStormMage",
        );
        assert_eq!(
            storm["actions"][0]["statSets"][0]["static"]["stat_text"]["active_skill_shock_chance_+%_final"],
            "100% more chance to [Shock]"
        );
        println!("Current actor/action and defence projections: {count} released gem rows.");
    }
}
