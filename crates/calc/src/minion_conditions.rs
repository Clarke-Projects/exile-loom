//! Exact summon → actor → action ownership and condition-bearing source
//! stat sets. No action rates, support inheritance or damage are guessed.
use serde_json::Value;
use std::sync::LazyLock;

static DATA: LazyLock<Value> = LazyLock::new(|| {
    let data: Value = serde_json::from_str(include_str!("minion-condition-actions.json"))
        .expect("checked minion condition extract");
    assert_eq!(data["schema"], 1);
    data
});

#[derive(Clone, Debug)]
pub struct OwnedAction<'a> {
    pub actor: &'a str,
    pub id: &'a str,
    pub name: &'a str,
    pub source: &'a str,
    pub description: Option<&'a str>,
    pub components: Vec<ConditionComponent<'a>>,
}
#[derive(Clone, Debug)]
pub struct ConditionComponent<'a> {
    pub label: &'a str,
    pub lines: Vec<(&'a str, &'a str)>,
}

/// The supplied action must already be joined to this actor by its exact
/// pinned skill list (bound Spectres use catalog::spectres::Catalog::lookup).
pub fn owned_action<'a>(actor: &'a str, id: &'a str) -> Option<OwnedAction<'a>> {
    let row = DATA["actions"].get(id)?;
    Some(OwnedAction {
        actor,
        id,
        name: row["name"].as_str()?,
        source: row["file"].as_str()?,
        description: row["description"].as_str(),
        components: row["components"]
            .as_array()?
            .iter()
            .filter_map(|row| {
                Some(ConditionComponent {
                    label: row["label"].as_str()?,
                    lines: row["stats"]
                        .as_object()?
                        .iter()
                        .filter_map(|(key, value)| Some((key.as_str(), value.as_str()?)))
                        .collect(),
                })
            })
            .collect(),
    })
}

/// Read the exact released native gem's action IDs. Each parent grant is
/// mapped to the source Minions.lua actor and that actor's exact skill list.
/// No display-name aliases or global minion actions can select an actor.
pub fn summon_actions(detail: &Value) -> Vec<OwnedAction<'static>> {
    if detail["state"] != "released" {
        return vec![];
    }
    let mut out = Vec::new();
    for id in detail["effects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["id"].as_str())
    {
        for actor in DATA["grants"][id]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            for id in DATA["actor_actions"][actor]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if let Some(action) = owned_action(actor, id) {
                    out.push(action);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn condition_metadata_only_attaches_to_exact_grant_and_stat_set() {
        let summon = |id| json!({"state":"released", "effects":[{"id":id}]});
        let mage = summon_actions(&summon("SummonSkeletalFrostMagesPlayer"));
        assert_eq!(mage.len(), 2);
        let projectile = mage
            .iter()
            .find(|r| r.id == "FrostBoltSkeletonMageMinion")
            .unwrap();
        assert_eq!(projectile.components[0].label, "Projectile");
        assert_eq!(
            projectile.components[0].lines[0].1,
            "100% more Freeze Buildup"
        );
        let brute = summon_actions(&summon("SummonSkeletalBrutesPlayer"));
        assert!(brute.iter().any(|a| a.id == "BoneshatterBruteMinion"));
        assert!(
            brute
                .iter()
                .any(|a| a.id == "ShatteringRoarSkeletalBruteMinion")
        );
        assert!(brute.iter().all(|a| a.actor == "RaisedSkeletonBrute"));
        assert!(summon_actions(&summon("Skeletal Brute")).is_empty());
        assert!(summon_actions(&summon("CommandSkeletalBrutesPlayer")).is_empty());
        assert!(owned_action("anything", "MASKelpDregCrossbow").is_none());
    }
}
