//! One exact linked support's additional Ward from upfront Life and Mana.
//! PoB v0.26.0 CalcOffence:2376–2398,2441–2452,2465–2503.
//! This is an isolated linked-base calculation, never a payable cost.
use super::skill_resources::{Support, support_effect};
use serde_json::Value;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WardAddition {
    pub action_id: String,
    pub action: String,
    pub support: &'static str,
    pub percent: u8,
    pub life: u32,
    pub mana: u32,
    pub extra: u32,
}

pub(crate) fn isolated_addition(
    detail: &Value,
    rank: Option<u64>,
    links: Option<&[Support<'_>]>,
) -> Option<WardAddition> {
    let ([link], "released") = (links?, detail["state"].as_str()?) else {
        return None;
    };
    let (support, effect_id, percent, eligible): (_, _, u8, &[_]) = match link.id {
        "Metadata/Items/Gems/SupportGemRunicExtraction" => (
            "Runic Extraction",
            "SupportRunicExtractionPlayer",
            20,
            &["Hit", "DamageOverTime"],
        ),
        "Metadata/Items/Gems/SupportGemScouringFlame" => {
            ("Scouring Flame", "SupportScouringFlamePlayer", 25, &["Hit"])
        }
        _ => return None,
    };
    let support_effect = support_effect(link)?;
    let rule = &support_effect["supportRules"];
    if support_effect["id"] != effect_id
        || support_effect["static"]["cost_multiplier"] != 100
        || !support_effect["static"]["costs"].is_null()
        || !rule["excluded_types"].is_null()
        || rule["supports_gems_only"] != false
        || rule["allowed_types"].as_array()?.iter().ne(eligible)
        || !support_effect["always"].as_array()?.iter().any(|text| {
            text.as_str().is_some_and(|text| {
                text.split_whitespace().collect::<Vec<_>>().join(" ")
                    == format!("Supported Skills Gain {percent}% of Life and Mana Cost as Extra Runic Ward Cost")
            })
        })
    {
        return None;
    }
    let [action] = detail["effects"].as_array()?.as_slice() else {
        return None;
    };
    let types = action["types"].as_array()?;
    if !eligible.iter().any(|t| types.iter().any(|v| v == t))
        || [
            "Triggered",
            "InbuiltTrigger",
            "TriggeredByChannel",
            "UsedByTotem",
            "SummonsTotem",
            "Trap",
            "Mine",
            "Minion",
            "MinionsCanExplode",
            "Persistent",
            "ReservationBecomesCost",
            "Channel",
            "HasNoCost",
        ]
        .iter()
        .any(|t| types.iter().any(|v| v == t))
    {
        return None;
    }
    let row = action["levels"].get(rank.filter(|r| (1..=40).contains(r))?.to_string())?;
    if !row["reservations"].is_null()
        || !action["static"]["reservations"].is_null()
        || !action["static"]["costs"].is_null()
    {
        return None;
    }
    let costs = row["costs"].as_object()?;
    if costs
        .keys()
        .any(|key| !matches!(key.as_str(), "Mana" | "Life" | "Ward"))
        || !["Mana", "Life"].iter().any(|key| costs.contains_key(*key))
    {
        return None;
    }
    let base = |key| match costs.get(key) {
        Some(value) => value.as_u64().filter(|n| *n <= 1_000_000).map(|n| n as u32),
        None => Some(0),
    };
    let life = base("Life")?;
    let mana = base("Mana")?;
    // Round each source independently in whole resource units. For known
    // integer rank inputs this is exact integer half-up, not a float heuristic.
    let amount = |cost: u32| (cost * u32::from(percent) + 50) / 100;
    Some(WardAddition {
        action_id: action["id"].as_str().filter(|id| !id.is_empty())?.into(),
        action: action["name"]
            .as_str()
            .filter(|name| !name.is_empty())?
            .into(),
        support,
        percent,
        life,
        mana,
        extra: amount(life) + amount(mana),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const LINK: &str = "Metadata/Items/Gems/SupportGemRunicExtraction";

    #[test]
    fn exact_single_link_uses_both_rounded_resources_and_refuses_other_contexts() {
        let active = json!({"state":"released","effects":[{
            "id":"DirectHit","name":"Direct hit","types":["Spell","Hit"],
            "levels":{"20":{"costs":{"Mana":7,"Life":7}}}
        }]});
        let support = json!({"state":"released","effects":[{
            "id":"SupportRunicExtractionPlayer",
            "supportRules":{"allowed_types":["Hit","DamageOverTime"],"supports_gems_only":false},
            "always":["Supported Skills Gain 20% of Life and Mana Cost as Extra Runic Ward Cost"],
            "static":{"cost_multiplier":100}
        }]});
        let link = Support {
            id: LINK,
            name: "Runic Extraction",
            detail: Some(&support),
        };
        let checked = [link.clone()];
        let calc = |d: &Value| isolated_addition(d, Some(20), Some(&checked));
        assert_eq!(calc(&active).unwrap().extra, 2);
        let mut test = active.clone();
        test["effects"][0]["levels"]["20"]["costs"] = json!({"Mana":0});
        assert_eq!(calc(&test).unwrap().extra, 0);
        for costs in [
            json!({"ManaPercent":12}),
            json!({"Life":7,"ManaPerMinute":60}),
            json!({"Ward":10}),
            json!({"Mana":7.5}),
        ] {
            test["effects"][0]["levels"]["20"]["costs"] = costs;
            assert!(calc(&test).is_none());
        }
        let mut test = active.clone();
        for types in [
            json!(["Spell"]),
            json!(["Hit", "Minion"]),
            json!(["Hit", "Triggered"]),
        ] {
            test["effects"][0]["types"] = types;
            assert!(calc(&test).is_none());
        }
        let mut test = active.clone();
        test["effects"]
            .as_array_mut()
            .unwrap()
            .push(active["effects"][0].clone());
        assert!(calc(&test).is_none());
        assert!(isolated_addition(&active, Some(20), Some(&[])).is_none());
        assert!(isolated_addition(&active, Some(20), Some(&[link.clone(), link])).is_none());
        assert!(isolated_addition(&active, Some(20), None).is_none());
        assert!(isolated_addition(&active, None, Some(&checked)).is_none());
        let mut test = support.clone();
        test["effects"][0]["id"] = json!("Another Action");
        let wrong = [Support {
            id: LINK,
            name: "Runic Extraction",
            detail: Some(&test),
        }];
        assert!(isolated_addition(&active, Some(20), Some(&wrong)).is_none());
    }
}
