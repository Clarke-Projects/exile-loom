//! Base Energy reference only. TotalCastTime modifiers and event frequency
//! belong to explicit combat inputs, not the saved skill or the gem's class.
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseEnergy {
    pub energy: f64,
    pub automatic_at_threshold: bool,
}

pub fn base_requirement(parent: &Value, child_cast_times_ms: &[f64]) -> Option<BaseEnergy> {
    use std::{collections::BTreeMap, sync::LazyLock};

    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Rule {
        ms_per_energy: u16,
        automatic_at_threshold: bool,
    }

    static RULES: LazyLock<BTreeMap<String, Rule>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("meta-energy-data.json"))
            .expect("build-verified Energy data")
    });
    if parent["state"] != "released"
        || !(1..=5).contains(&child_cast_times_ms.len())
        || child_cast_times_ms
            .iter()
            .any(|ms| !(1. ..=3_600_000.).contains(ms))
    {
        return None;
    }
    let mut effects = parent["effects"]
        .as_array()?
        .iter()
        .filter(|e| e["supportRules"].is_object());
    let id = effects.next()?["id"].as_str()?;
    if effects.next().is_some() {
        return None;
    }
    let rule = RULES.get(id)?;
    let total: f64 = child_cast_times_ms.iter().sum();
    Some(BaseEnergy {
        energy: total / f64::from(rule.ms_per_energy),
        automatic_at_threshold: rule.automatic_at_threshold,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exact_energy_link_sums_child_base_times_without_a_trigger_rate() {
        let parent = |id| json!({"state":"released","effects":[{"id":id,"supportRules":{}}]});
        let auto =
            base_requirement(&parent("SupportMetaCastOnBlockPlayer"), &[600., 750.]).unwrap();
        assert_eq!(auto.energy, 135.);
        assert!(auto.automatic_at_threshold);
        let manual =
            base_requirement(&parent("SupportElementalInvocationPlayer"), &[600., 750.]).unwrap();
        assert_eq!(manual.energy, 135.);
        assert!(!manual.automatic_at_threshold);
        assert!(base_requirement(&parent("SupportMetaCastOnBlockPlayer"), &[600., 0.]).is_none());
        assert!(base_requirement(&parent("SupportDemonMagusPlayer"), &[600.]).is_none());
    }
}
