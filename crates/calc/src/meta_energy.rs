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

/// Exact observed Energy in hundredths. The preview needs the live tooltip's
/// actual maximum and gain, not the unmodified linked-cast reference.
pub fn parse_observed_energy(text: &str) -> Option<u32> {
    let (whole, fractional) = text.trim().split_once('.').unwrap_or((text.trim(), ""));
    if whole.is_empty()
        || !whole.bytes().all(|c| c.is_ascii_digit())
        || fractional.len() > 2
        || !fractional.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let whole = whole.parse::<u32>().ok()?.checked_mul(100)?;
    let fraction = match fractional.len() {
        0 => 0,
        1 => fractional.parse::<u32>().ok()? * 10,
        _ => fractional.parse::<u32>().ok()?,
    };
    whole.checked_add(fraction).filter(|n| *n <= 100_000_000)
}

pub fn events_until_threshold(maximum: u32, current: u32, per_event: u32) -> Option<u32> {
    (maximum > 0 && current <= maximum && per_event > 0)
        .then(|| (maximum - current).div_ceil(per_event))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn observed_energy_is_exact_in_hundredths_and_counts_only_the_next_trigger() {
        let read = |s| parse_observed_energy(s).unwrap();
        assert_eq!(read("39.25"), 3925);
        assert_eq!(read("39.2"), 3920);
        assert_eq!(
            events_until_threshold(read("120"), read("0"), read("39.25")),
            Some(4)
        );
        assert_eq!(
            events_until_threshold(read("120"), read("5"), read("39.25")),
            Some(3)
        );
        assert_eq!(
            events_until_threshold(read("120"), read("120"), read("30")),
            Some(0)
        );
        assert!(events_until_threshold(read("120"), read("121"), read("30")).is_none());
        assert!(events_until_threshold(read("120"), read("0"), read("0")).is_none());
        for malformed in ["", "-1", "3,2", "1.234", "NaN", "1e2"] {
            assert!(parse_observed_energy(malformed).is_none());
        }
    }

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
