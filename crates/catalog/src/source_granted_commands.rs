//! Source proof for class-granted minion commands. A separate command is
//! never a second summon: ownership comes from the primary ascendancy grant,
//! raw node IDs, and the exact ordered monster action list.
use crate::{source_actors::Inputs, source_skills::SourceGem};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const PREFIX: &str = "Metadata/Items/Gem/SkillGemAscendancy";
struct Actor {
    actor: &'static str,
    primary: &'static str,
    summon: &'static str,
    node: &'static str,
    commands: &'static [(&'static str, &'static str, &'static str)],
}
const ACTORS: &[Actor] = &[
    Actor {
        actor: "FireDjinn",
        primary: "SummonFireDjinn",
        summon: "SummonFireDjinnPlayer",
        node: "34207",
        commands: &[
            (
                "34207",
                "SummonFireDjinn",
                "CommandFireDjinnLivingBombPlayer",
            ),
            (
                "64591",
                "CommandFireDjinnFlameRunes",
                "CommandFireDjinnFireRunesPlayer",
            ),
            (
                "25683",
                "CommandFireDjinnMeteor",
                "CommandFireDjinnMeteorPlayer",
            ),
            (
                "14131",
                "CommandFireDjinnMassFusillade",
                "CommandFireDjinnMassFusillade",
            ),
        ],
    },
    Actor {
        actor: "SandDjinn",
        primary: "SummonSandDjinn",
        summon: "SummonSandDjinnPlayer",
        node: "13289",
        commands: &[
            (
                "13289",
                "SummonSandDjinn",
                "CommandSandDjinnKnifeThrowPlayer",
            ),
            (
                "23265",
                "CommandSandExplodeTeleport",
                "CommandSandDjinnExplosiveTeleportPlayer",
            ),
            (
                "25653",
                "CommandSandDaggerSlam",
                "CommandSandDjinnHandSlamPlayer",
            ),
        ],
    },
    Actor {
        actor: "WaterDjinn",
        primary: "SummonWaterDjinn",
        summon: "SummonWaterDjinnPlayer",
        node: "32705",
        commands: &[
            ("32705", "SummonWaterDjinn", "CommandWaterDjinnBubblePlayer"),
            (
                "10561",
                "CommandWaterDjinnGroundBurst",
                "CommandWaterDjinnGroundBurstPlayer",
            ),
            (
                "43426",
                "CommandWaterDjinnESRecharge",
                "CommandWaterDjinnESRechargePlayer",
            ),
            (
                "45602",
                "CommandWaterDjinnOasis",
                "CommandWaterDjinnOasisPlayer",
            ),
        ],
    },
];
fn has(v: &Value, id: &str) -> bool {
    v.as_array().is_some_and(|a| a.iter().any(|v| v == id))
}
fn node_grants(nodes: &Value, node: &str, gem: &str) -> bool {
    nodes[node]["ascendancy"] == "Sorceress3"
        && nodes[node]["granted_skill"] == gem
        && nodes[node]["hash"]
            .as_u64()
            .map(|n| n.to_string())
            .as_deref()
            == Some(node)
}
fn wrapper_offset(raw: &Value, primary: bool) -> Option<usize> {
    if !has(&raw["active_skill"]["types"], "CommandsMinions") {
        return None;
    }
    let sets = raw["stat_sets"].as_array()?;
    let [set] = sets.as_slice() else { return None };
    let stats = set["static"]["stats"].as_array()?;
    for flag in ["skill_is_command", "base_deal_no_damage"] {
        if stats
            .iter()
            .filter(|s| s["id"] == flag && s["value"] == 1)
            .count()
            != 1
        {
            return None;
        }
    }
    let mut offsets = stats
        .iter()
        .enumerate()
        .filter(|(_, s)| s["id"] == "command_minion_skill_index_offset");
    let (index, offset) = match offsets.next() {
        Some((index, s)) if s["type"] == "constant" => {
            (Some(index), usize::try_from(s["value"].as_u64()?).ok()?)
        }
        None if primary => (None, 0),
        _ => return None,
    };
    if offsets.next().is_some() || (primary != (offset == 0)) {
        return None;
    }
    if set["per_level"].as_object()?.values().any(|r| {
        r["stats"].as_array().is_some_and(|a| {
            a.iter()
                .any(|s| s["id"] == "command_minion_skill_index_offset")
                || index.and_then(|j| a.get(j)).is_some_and(|row| {
                    !row.is_null() && row["value"].as_u64() != Some(offset as u64)
                })
        })
    }) {
        return None;
    }
    Some(offset)
}
fn exact_effects(detail: &Value, expected: &[&str]) -> bool {
    detail["state"] == "released"
        && detail["effects"].as_array().is_some_and(|a| {
            a.len() == expected.len()
                && expected
                    .iter()
                    .all(|id| a.iter().filter(|x| x["id"] == *id).count() == 1)
        })
}
/// Derive source ownership only. No runtime grant/roster is manufactured:
/// the shared saved-build path must separately prove legal allocation of the
/// owning and command nodes before using the row.
pub fn apply(
    gems: &mut BTreeMap<String, SourceGem>,
    i: Inputs<'_>,
    game_constants: &Value,
    monsters: &Value,
    tree: &Value,
) -> Result<usize, String> {
    let constant = game_constants["SkillDamageBaseEffectiveness"]
        .as_f64()
        .filter(|n| n.is_finite() && *n > 0.)
        .ok_or("Missing source skill damage constant.")?;
    for gem in gems.values_mut() {
        if let Some(detail) = gem.detail.as_object_mut() {
            detail.remove("sourceGrantedCommand");
        }
    }
    let nodes = &tree["passives"];
    let mut rows = BTreeMap::new();
    for a in ACTORS {
        let primary_id = format!("{PREFIX}{}", a.primary);
        let Some(primary) = gems.get(&primary_id) else {
            continue;
        };
        let owner = &primary.detail["sourceMinionActors"]["actors"][a.actor];
        if owner["grant"] != a.summon
            || !node_grants(nodes, a.node, &primary_id)
            || !has(
                &i.raw_skills[a.summon]["active_skill"]["types"],
                "CreatesMinion",
            )
        {
            continue;
        }
        let Some(native) = owner["source"]["nativeId"].as_str() else {
            continue;
        };
        let Some(order) = monsters[native]["granted_effects"].as_array() else {
            continue;
        };
        let actions = &owner["source"]["actions"];
        if i.actors[a.actor]["skillList"].as_array() != Some(order)
            || !actions.as_array().is_some_and(|xs| {
                xs.len() == order.len() && xs.iter().zip(order).all(|(x, id)| x["id"] == *id)
            })
        {
            continue;
        }
        for &(node, gem, wrapper) in a.commands {
            let id = format!("{PREFIX}{gem}");
            let Some(g) = gems.get(&id) else { continue };
            let is_primary = gem == a.primary;
            let expected = if is_primary {
                vec![a.summon, wrapper]
            } else {
                vec![wrapper]
            };
            if !node_grants(nodes, node, &id) || !exact_effects(&g.detail, &expected) {
                continue;
            }
            let Some(offset) = wrapper_offset(&i.raw_skills[wrapper], is_primary) else {
                continue;
            };
            let Some(child) = order.get(offset).and_then(Value::as_str) else {
                continue;
            };
            if !actions[offset]["statSets"].as_array().is_some_and(|sets| {
                sets.iter().any(|s| {
                    s["static"]["stats"].as_array().is_some_and(|stats| {
                        stats.iter().any(|st| st["id"] == "is_commandable_skill")
                    })
                })
            }) {
                continue;
            }
            let hit = crate::source_commands::project_command(
                i,
                constant,
                owner,
                &primary.detail["sourceMinionBasic"],
                a.actor,
                wrapper,
                child,
            );
            // The owned raw action is retained even when a particular damage
            // component has no independently verified numerical projection.
            // Neither a missing component nor a utility action is a zero hit.
            let row = json!({
                "schema":1,"node":node,"ownerNode":a.node,"ascendancy":"Sorceress3",
                "ownerGem":primary_id,"ownerGrant":a.summon,"actor":a.actor,
                "command":wrapper,"action":child,"offset":offset,
                "actionSource":actions[offset],"hit":hit
            });
            rows.insert(id, row);
        }
    }
    let count = rows.len();
    for (id, row) in rows {
        gems.get_mut(&id)
            .expect("exact source gem was verified")
            .detail["sourceGrantedCommand"] = row;
    }
    Ok(count)
}

/// A new immutable source contract: previous v12 projections remain
/// independently replayable without these additional source rows.
pub fn apply_contract(
    gems: &mut BTreeMap<String, SourceGem>,
    i: Inputs<'_>,
    game_constants: &Value,
    monsters: &Value,
    character_constants: &Value,
    tree: &Value,
) -> Result<usize, String> {
    let count = crate::source_commands::apply_scaled_contract(
        gems,
        i,
        game_constants,
        monsters,
        character_constants,
    )?;
    apply(gems, i, game_constants, monsters, tree)?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    #[test]
    fn rank_specific_command_offset_cannot_forge_owned_child() {
        let mut raw = json!({"active_skill":{"types":["CommandsMinions"]},"stat_sets":[{"static":{"stats":[
          {"id":"skill_is_command","value":1},{"id":"base_deal_no_damage","value":1},
          {"id":"command_minion_skill_index_offset","type":"constant","value":1}
        ]},"per_level":{"1":{},"2":{"stats":[null,null,{"value":1}]}}}]});
        assert_eq!(wrapper_offset(&raw, false), Some(1));
        raw["stat_sets"][0]["per_level"]["2"]["stats"][2]["value"] = json!(2);
        assert!(wrapper_offset(&raw, false).is_none());
    }
    #[test]
    #[ignore = "requires actual independently acquired direct official archive"]
    fn exact_current_grant_command_ownership() {
        let root = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_ARCHIVE").unwrap());
        let bytes = std::fs::read(root.join("manifest.json")).unwrap();
        let m: Value = serde_json::from_slice(&bytes).unwrap();
        let source = patches::source_tables::open_verified_source(
            &root,
            m["gameVersion"].as_str().unwrap(),
            m["archive"]["sha256"].as_str().unwrap(),
            &format!("{:x}", Sha256::digest(&bytes)),
        )
        .unwrap();
        let t = |k: &str| &source.tables[k];
        let mut gems =
            crate::source_skills::normalize_gems(t("skill_gems.min.json"), t("skills.min.json"))
                .unwrap();
        let inputs = Inputs {
            raw_skills: t("skills.min.json"),
            actors: t("calculator/Minions.min.json"),
            actor_actions: t("calculator/Skills/minion.min.json"),
            misc: t("calculator/Misc.min.json"),
            level_scaling: t("level_scaling.min.json"),
            default_monster_stats: t("default_monster_stats.min.json"),
        };
        crate::source_commands::apply_scaled_contract(
            &mut gems,
            inputs,
            t("game_constants.min.json"),
            t("monsters.min.json"),
            t("character_constants.min.json"),
        )
        .unwrap();
        let count = apply(
            &mut gems,
            inputs,
            t("game_constants.min.json"),
            t("monsters.min.json"),
            t("passive_skill_trees/Default.min.json"),
        )
        .unwrap();
        assert_eq!(count, 11);
        for a in ACTORS {
            for &(node, gem, wrapper) in a.commands {
                let detail = &gems[&format!("{PREFIX}{gem}")].detail;
                let row = &detail["sourceGrantedCommand"];
                assert_eq!(row["node"], node);
                assert_eq!(row["ownerNode"], a.node);
                assert_eq!(row["command"], wrapper);
                if gem != a.primary {
                    assert!(detail.get("sourceMinionActors").is_none());
                }
                let ranges = row["hit"]["parts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|p| json!({"part":p["id"],"rank20":p["levels"]["20"]}))
                    .collect::<Vec<_>>();
                println!(
                    "{gem}: actor {} offset {} child {} projected {:?}",
                    row["actor"], row["offset"], row["action"], ranges
                );
            }
        }
        let mut changed = t("passive_skill_trees/Default.min.json").clone();
        changed["passives"]["64591"]["granted_skill"] = json!("forged");
        assert_eq!(
            apply(
                &mut gems,
                inputs,
                t("game_constants.min.json"),
                t("monsters.min.json"),
                &changed
            )
            .unwrap(),
            10
        );
        assert!(
            gems[&format!("{PREFIX}CommandFireDjinnFlameRunes")]
                .detail
                .get("sourceGrantedCommand")
                .is_none()
        );
    }
}
