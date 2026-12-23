//! Grant identity for a selected official effect. No rank, activation, or
//! skill behavior is inferred from a tooltip, artwork, name or class.
use builds::drafts::Catalog;
use passives::{RouteGraph, RouteState};
use serde_json::Value;
use std::{collections::BTreeSet, sync::LazyLock};

static EVIDENCE: LazyLock<Result<Value, serde_json::Error>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../docs/evidence/ascendancy-skill-grants-1.0.0.4.json"
    ))
});

#[derive(Debug, PartialEq, Eq)]
pub enum Identity {
    Verified {
        gem_id: String,
        action_ids: Vec<String>,
    },
    Unavailable(&'static str),
}

#[derive(Debug, PartialEq, Eq)]
pub struct VariantGrant {
    pub node_id: String,
    pub effect_id: u32,
    pub identity: Identity,
}

fn verify(
    record: &Value,
    node: &catalog::Node,
    grant: &Value,
    catalog: &Catalog<'_>,
) -> Option<Identity> {
    if node.ascendancy.as_deref() != record["ascendancy_id"].as_str()
        || record["official_icon"].as_str()? != grant["gemSkill"].as_str()?
    {
        return None;
    }
    let id = record["gem_id"].as_str()?;
    let ids = record["action_ids"]
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<Vec<_>>>()?;
    let detail = catalog.skill_detail(id)?;
    if detail["state"] != "released" || ids.is_empty() {
        return None;
    }
    let exact = detail["effects"]
        .as_array()?
        .iter()
        .map(|x| x["id"].as_str())
        .collect::<Option<Vec<_>>>()?;
    if exact.len() != ids.len()
        || exact.into_iter().collect::<BTreeSet<_>>() != ids.iter().copied().collect()
    {
        return None;
    }
    Some(Identity::Verified {
        gem_id: id.to_owned(),
        action_ids: ids.into_iter().map(str::to_owned).collect(),
    })
}

/// No selection means no skill grant. Allocated stat-only variants stay out
/// of this result. A selected skill-bearing effect without exact active
/// source evidence is reported separately from a verified identity.
pub fn selected_grants(
    graph: &RouteGraph,
    tree: &catalog::Tree,
    route: &RouteState,
    catalog: &Catalog<'_>,
) -> Result<Vec<VariantGrant>, Box<dyn std::error::Error>> {
    let choices = graph
        .selected_ascendancy_effects(route)
        .map_err(|error| error.note())?;
    let evidence = EVIDENCE.as_ref()?;
    let records = evidence["checked_grants"]
        .as_array()
        .ok_or("Missing verified ascendancy skill grant index")?;
    let mut out = Vec::new();
    for (node_id, &effect_id) in choices {
        let node = tree
            .nodes
            .iter()
            .find(|node| node.id == *node_id)
            .ok_or("Allocated ascendancy variant is not in the active skill tree")?;
        let source: Value = serde_json::from_str(&node.raw)?;
        let choices = source["variantEffects"]
            .as_array()
            .ok_or("Missing choices for allocated ascendancy variant")?;
        let mut matches = choices.iter().filter(|row| row["effect"] == effect_id);
        let choice = matches
            .next()
            .ok_or("Selected effect not in the active skill tree")?;
        if matches.next().is_some() {
            return Err("Repeated selected effect in the active skill tree".into());
        }
        let Some(grant) = choice.get("grantedSkill").filter(|row| !row.is_null()) else {
            continue;
        };
        let mut matches = records.iter().filter(|row| {
            row["node_id"].as_str() == Some(node_id.as_str()) && row["effect_id"] == effect_id
        });
        let identity = match (matches.next(), matches.next()) {
            (Some(row), None) => verify(row, node, grant, catalog).unwrap_or(
                Identity::Unavailable("Active source no longer matches the pinned skill grant"),
            ),
            _ => Identity::Unavailable("No unique checked skill grant for this exact effect"),
        };
        out.push(VariantGrant {
            node_id: node_id.to_owned(),
            effect_id,
            identity,
        });
    }
    Ok(out)
}

/// Exact ordinary Infernalist grant (not a socketable gem). Derive roster
/// capacity only from allocated, class-resolved official source nodes.
pub const HOUND_GEM: &str = "Metadata/Items/Gem/SkillGemAscendancySummonInfernalHound";
pub const HOUND_NODE: &str = "17754";
pub const HOUND_GRANT_STAT: &str = "Grants Skill: <underline>{Summon Infernal Hound}";
const PACK_NODE: &str = "10694";

pub fn infernal_hound_roster(
    tree: &catalog::Tree,
    route: &RouteState,
    catalog: &Catalog<'_>,
) -> Option<u64> {
    if !route.ascendancy.contains(HOUND_NODE) {
        return None;
    }
    let grant = tree.nodes.iter().find(|n| n.id == HOUND_NODE)?;
    let raw: Value = serde_json::from_str(&grant.raw).ok()?;
    if grant.ascendancy.as_deref() != Some("Witch1")
        || raw["grantedSkill"]["baseType"] != "Summon Infernal Hound"
        || !raw["stats"]
            .as_array()?
            .iter()
            .any(|v| v.as_str() == Some(HOUND_GRANT_STAT))
    {
        return None;
    }
    let detail = catalog.skill_detail(HOUND_GEM)?;
    let effects = detail["effects"].as_array()?;
    if detail["state"] != "released"
        || effects.len() != 2
        || !effects.iter().any(|e| {
            e["id"] == "SummonInfernalHoundPlayer"
                && e["types"]
                    .as_array()
                    .is_some_and(|tags| tags.iter().any(|t| t == "HasReservation"))
        })
        || !effects
            .iter()
            .any(|e| e["id"] == "CommandInfernalHoundPlayer")
    {
        return None;
    }
    let base = calc::minions::infernal_hound_grant_roster()?;
    if route.ascendancy.contains(PACK_NODE) {
        let pack = tree.nodes.iter().find(|n| n.id == PACK_NODE)?;
        let raw: Value = serde_json::from_str(&pack.raw).ok()?;
        if pack.ascendancy.as_deref() != Some("Witch1")
            || raw["stats"].as_array()?.as_slice()
                != [Value::from("Summon 2 additional Infernal Hounds")]
        {
            return None;
        }
        return Some(base + 2);
    }
    Some(base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exact_selected_variant_resolves_rename_without_guessing_level_or_activating_siblings() {
        let release = catalog::default_release();
        let data = Catalog::new(&release);
        let tree = catalog::tree(&release).unwrap();
        let graph = RouteGraph::with_ascendancy(&tree, "Ranger", "Ranger3").unwrap();
        let route = RouteState::from_json(&json!({
            "budget": null, "allocated":[], "ascendancy":["49503", "57141"],
        }))
        .unwrap();
        assert!(
            selected_grants(&graph, &tree, &route, &data)
                .unwrap()
                .is_empty()
        );
        let acidic = graph
            .set_ascendancy_effect(&route, "57141", Some(58379))
            .unwrap();
        let rows = selected_grants(&graph, &tree, &acidic, &data).unwrap();
        assert_eq!(
            rows,
            [VariantGrant {
                node_id: "57141".into(),
                effect_id: 58379,
                identity: Identity::Verified {
                    gem_id: "Metadata/Items/Gem/SkillGemAscendancyPoisonousConcoction".into(),
                    action_ids: vec!["AcidicConcoctionPlayer".into()],
                },
            }]
        );
        let fire = graph
            .set_ascendancy_effect(&acidic, "57141", Some(38004))
            .unwrap();
        let rows = selected_grants(&graph, &tree, &fire, &data).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].effect_id, 38004);
        let mut altered = tree.clone();
        let node = altered
            .nodes
            .iter_mut()
            .find(|row| row.id == "57141")
            .unwrap();
        let mut raw: Value = serde_json::from_str(&node.raw).unwrap();
        raw["variantEffects"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|choice| choice["effect"] == 38004)
            .unwrap()["grantedSkill"]["gemSkill"] = json!("https://example.invalid/same-name.png");
        node.raw = raw.to_string();
        assert_eq!(
            selected_grants(&graph, &altered, &fire, &data).unwrap()[0].identity,
            Identity::Unavailable("Active source no longer matches the pinned skill grant"),
        );
    }
}
