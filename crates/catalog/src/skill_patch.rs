//! Typed, exact-before reviewed changes for existing gem resource records.
//! All changes are confined to known action/rank costs and support multipliers.
//! This is staging machinery, not permission to activate a new data version.
use crate::{Module, Result};
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Resource {
    Mana,
    ManaPerMinute,
    ManaPercent,
    ManaPercentPerMinute,
    UnreservedManaPercent,
    Life,
    LifePerMinute,
    LifePercent,
    LifePercentPerMinute,
    EnergyShield,
    EnergyShieldPerMinute,
    EnergyShieldPercent,
    EnergyShieldPercentPerMinute,
    Ward,
    WardPerMinute,
    WardPercent,
    Rage,
    RagePerMinute,
}
impl Resource {
    // Exact current client CostTypes identities, not user-provided JSON paths.
    pub fn id(self) -> &'static str {
        match self {
            Self::Mana => "Mana",
            Self::ManaPerMinute => "ManaPerMinute",
            Self::ManaPercent => "ManaPercent",
            Self::ManaPercentPerMinute => "ManaPercentPerMinute",
            Self::UnreservedManaPercent => "UnreservedManaPercent",
            Self::Life => "Life",
            Self::LifePerMinute => "LifePerMinute",
            Self::LifePercent => "LifePercent",
            Self::LifePercentPerMinute => "LifePercentPerMinute",
            Self::EnergyShield => "ES",
            Self::EnergyShieldPerMinute => "ESPerMinute",
            Self::EnergyShieldPercent => "ESPercent",
            Self::EnergyShieldPercentPerMinute => "ESPercentPerMinute",
            Self::Ward => "Ward",
            Self::WardPerMinute => "WardPerMinute",
            Self::WardPercent => "WardPercent",
            Self::Rage => "Rage",
            Self::RagePerMinute => "RagePerMinute",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GemModule {
    Active,
    Support,
}
impl GemModule {
    pub fn module(self) -> Module {
        match self {
            Self::Active => Module::Skills,
            Self::Support => Module::Supports,
        }
    }
}

#[derive(Clone, Debug)]
pub enum ResourceEdit {
    RankCost {
        effect: String,
        rank: u16,
        kind: Resource,
        before: Option<u32>,
        after: Option<u32>,
    },
    SupportCostMultiplier {
        effect: String,
        before: Option<u32>,
        after: Option<u32>,
    },
}
impl ResourceEdit {
    pub fn receipt(&self) -> (String, String, String) {
        let show =
            |value: Option<u32>| value.map_or_else(|| "Not recorded".into(), |v| v.to_string());
        match self {
            Self::RankCost {
                effect,
                rank,
                kind,
                before,
                after,
            } => (
                format!("{effect} · rank {rank} · {}", kind.id()),
                show(*before),
                show(*after),
            ),
            Self::SupportCostMultiplier {
                effect,
                before,
                after,
            } => (
                format!("{effect} · cost multiplier (%)"),
                show(*before),
                show(*after),
            ),
        }
    }
}

fn update_field(
    object: &mut Value,
    group: &str,
    field: &str,
    before: Option<u32>,
    after: Option<u32>,
) -> Result<()> {
    if before == after {
        return Err("Resource edit must change an exact value.".into());
    }
    let obj = object
        .as_object_mut()
        .ok_or("Resource record is not an object.")?;
    // Absent map and absent field are different from malformed/null values.
    let actual = match obj.get(group) {
        None => None,
        Some(v) => v
            .as_object()
            .ok_or("Resource entry is not an object.")?
            .get(field)
            .map(|v| {
                v.as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .ok_or("Resource value is not a bounded nonnegative integer.")
            })
            .transpose()?,
    };
    if actual != before {
        return Err(format!(
            "Resource before-value mismatch for {field}: expected {before:?}, found {actual:?}."
        )
        .into());
    }
    if let Some(value) = after {
        let map = obj
            .entry(group.to_owned())
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or("Resource entry is not an object.")?;
        map.insert(field.to_owned(), json!(value));
    } else {
        let map = obj
            .get_mut(group)
            .and_then(Value::as_object_mut)
            .ok_or("Missing resource entry to remove.")?;
        map.remove(field)
            .ok_or("Missing exact resource value to remove.")?;
        if map.is_empty() {
            obj.remove(group);
        }
    }
    Ok(())
}

pub(crate) fn apply(detail: &Value, module: GemModule, edits: &[ResourceEdit]) -> Result<Value> {
    if edits.is_empty() || edits.len() > 2048 {
        return Err("Invalid resource change count for one gem.".into());
    }
    let mut result = detail.clone();
    let effects = result["effects"]
        .as_array_mut()
        .ok_or("Missing exact gem effects.")?;
    let mut used = BTreeSet::new();
    for edit in edits {
        let (id, rank, field, before, after) = match edit {
            ResourceEdit::RankCost {
                effect,
                rank,
                kind,
                before,
                after,
            } => {
                if !(1..=100).contains(rank) {
                    return Err("Invalid skill rank for resource change.".into());
                }
                (effect, Some(*rank), kind.id(), *before, *after)
            }
            ResourceEdit::SupportCostMultiplier {
                effect,
                before,
                after,
            } => {
                if module != GemModule::Support {
                    return Err("Support cost multiplier requires a support gem.".into());
                }
                (effect, None, "cost_multiplier", *before, *after)
            }
        };
        if id.is_empty() || !used.insert((id.as_str(), rank, field)) {
            return Err("Empty or duplicate exact resource edit.".into());
        }
        let mut matches = effects.iter_mut().filter(|v| v["id"].as_str() == Some(id));
        let effect = matches.next().ok_or("Exact resource action not found.")?;
        if matches.next().is_some() {
            return Err("Ambiguous resource action identity.".into());
        }
        if let Some(rank) = rank {
            // Do not synthesize a missing action/rank; a new rank needs a full
            // source-attested action row, not a resource-only edit.
            let record = effect
                .get_mut("levels")
                .and_then(Value::as_object_mut)
                .and_then(|rows| rows.get_mut(&rank.to_string()))
                .ok_or("Exact resource rank does not exist.")?;
            update_field(record, "costs", field, before, after)?;
        } else {
            update_field(effect, "static", field, before, after)?;
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_rank_edits_are_atomic_and_preserve_unrelated_values() {
        let before = json!({"effects":[{"id":"action","levels":{"1":{"costs":{"Mana":3,"Ward":7},"effects":[{"line":"unchanged"}]},"2":{"costs":{"Mana":8}}}}],"other":12});
        let edit = ResourceEdit::RankCost {
            effect: "action".into(),
            rank: 1,
            kind: Resource::Mana,
            before: Some(3),
            after: Some(5),
        };
        let output = apply(&before, GemModule::Active, std::slice::from_ref(&edit)).unwrap();
        assert_eq!(
            output["effects"][0]["levels"]["1"]["costs"],
            json!({"Mana":5,"Ward":7})
        );
        assert_eq!(
            output["effects"][0]["levels"]["1"]["effects"],
            before["effects"][0]["levels"]["1"]["effects"]
        );
        assert_eq!(
            output["effects"][0]["levels"]["2"],
            before["effects"][0]["levels"]["2"]
        );
        assert!(apply(&before, GemModule::Active, &[edit.clone(), edit.clone()]).is_err());
        assert_eq!(before["effects"][0]["levels"]["1"]["costs"]["Mana"], 3);
        assert!(apply(&output, GemModule::Active, &[edit]).is_err());
        let absent = ResourceEdit::RankCost {
            effect: "action".into(),
            rank: 3,
            kind: Resource::Mana,
            before: None,
            after: Some(1),
        };
        assert!(apply(&before, GemModule::Active, &[absent]).is_err());
    }
    #[test]
    fn exact_absence_is_not_zero_or_null_and_supports_are_scoped() {
        let before =
            json!({"effects":[{"id":"a","static":{"cost_multiplier":120},"levels":{"1":{}}}]});
        let support = ResourceEdit::SupportCostMultiplier {
            effect: "a".into(),
            before: Some(120),
            after: Some(100),
        };
        assert!(apply(&before, GemModule::Active, std::slice::from_ref(&support)).is_err());
        assert_eq!(
            apply(&before, GemModule::Support, &[support]).unwrap()["effects"][0]["static"]["cost_multiplier"],
            100
        );
        let add = ResourceEdit::RankCost {
            effect: "a".into(),
            rank: 1,
            kind: Resource::Mana,
            before: None,
            after: Some(0),
        };
        let with_zero = apply(&before, GemModule::Active, std::slice::from_ref(&add)).unwrap();
        assert_eq!(with_zero["effects"][0]["levels"]["1"]["costs"]["Mana"], 0);
        assert!(apply(&with_zero, GemModule::Active, std::slice::from_ref(&add)).is_err());
        let mut malformed = before.clone();
        malformed["effects"][0]["levels"]["1"]["costs"] = json!(null);
        assert!(apply(&malformed, GemModule::Active, &[add]).is_err());
        let remove = ResourceEdit::RankCost {
            effect: "a".into(),
            rank: 1,
            kind: Resource::Mana,
            before: Some(0),
            after: None,
        };
        assert_eq!(
            apply(&with_zero, GemModule::Active, &[remove]).unwrap(),
            before
        );
    }
}
