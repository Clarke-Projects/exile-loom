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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AilmentEvent {
    /// One enemy was Frozen by a qualifying skill hit while the host was active.
    Freeze,
    /// One enemy was Shocked by a qualifying skill hit while the host was active.
    Shock,
}

/// A base-rank, zero-quality reference, before external modifiers or rounding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EventProfile {
    pub increased_energy: u32,
    pub manual_base_cap: Option<u32>,
}

impl EventProfile {
    /// Enemy Power must be explicitly supplied in hundredths. Damage threshold
    /// cases (Ignite and Critical Hit) and minion death have different rules.
    pub fn energy_before_rounding(self, event: AilmentEvent, power_hundredths: u32) -> Option<f64> {
        let factor = match event {
            AilmentEvent::Freeze => 10.,
            AilmentEvent::Shock => 1.,
        };
        (power_hundredths > 0).then(|| {
            f64::from(power_hundredths) * factor * (100. + f64::from(self.increased_energy))
                / 10_000.
        })
    }
}

/// Match the ordinary gem and both of its exact native action IDs. This is
/// independent of linked child damage and never generates a cast or energy rate.
pub fn ailment_event_profile(gem: &str, detail: &Value, rank: u64) -> Option<EventProfile> {
    use std::sync::LazyLock;
    static DATA: LazyLock<Value> = LazyLock::new(|| {
        serde_json::from_str(include_str!("meta-event-data.json")).expect("verified Meta events")
    });
    let pinned = DATA["profiles"].get(gem)?;
    let index = usize::try_from(rank.checked_sub(1)?).ok()?;
    let increase = pinned["ranks"].get(index)?.as_u64()?;
    let [base, support] = detail["effects"].as_array()?.as_slice() else {
        return None;
    };
    if detail["state"] != "released"
        || base["id"] != pinned["owner"]
        || base["always"] != pinned["always"]
        || support["id"] != pinned["support"]
        || !support["supportRules"].is_object()
    {
        return None;
    }
    let level = &base["levels"][rank.to_string()];
    if increase == 0 {
        if !level["effects"].is_null() {
            return None;
        }
    } else {
        let [part] = level["effects"].as_array()?.as_slice() else {
            return None;
        };
        if part["set"] != pinned["owner"]
            || part["lines"] != serde_json::json!([format!("{increase}% increased Energy gained")])
        {
            return None;
        }
    }
    Some(EventProfile {
        increased_energy: u32::try_from(increase).ok()?,
        manual_base_cap: pinned["cap"].as_u64().and_then(|n| u32::try_from(n).ok()),
    })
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
    fn one_qualifying_ailment_has_exact_energy_but_never_supplies_a_trigger() {
        let data: Value = serde_json::from_str(include_str!("meta-event-data.json")).unwrap();
        for (gem, expected, manual_cap) in [
            (
                "Metadata/Items/Gems/SkillGemCastOnElementalAilment",
                57,
                None,
            ),
            (
                "Metadata/Items/Gem/SkillGemElementalInvocation",
                68,
                Some(500),
            ),
        ] {
            let profile = &data["profiles"][gem];
            let mut detail = json!({"state":"released","effects":[
                {"id":profile["owner"],"always":profile["always"],"levels":{"20":{"effects":[
                    {"set":profile["owner"],"lines":[format!("{expected}% increased Energy gained")]}
                ]}}},
                {"id":profile["support"],"supportRules":{}}
            ]});
            let rank20 = ailment_event_profile(gem, &detail, 20).unwrap();
            assert_eq!(rank20.increased_energy, expected);
            assert_eq!(rank20.manual_base_cap, manual_cap);
            assert_eq!(
                rank20.energy_before_rounding(AilmentEvent::Freeze, 250),
                Some(if expected == 57 { 39.25 } else { 42. })
            );
            assert_eq!(
                rank20.energy_before_rounding(AilmentEvent::Shock, 250),
                Some(if expected == 57 { 3.925 } else { 4.2 })
            );
            assert_eq!(rank20.energy_before_rounding(AilmentEvent::Freeze, 0), None);
            assert!(ailment_event_profile(gem, &detail, 41).is_none());
            assert!(
                ailment_event_profile("Metadata/Items/Gems/SkillGemCastOnCritical", &detail, 20)
                    .is_none()
            );
            detail["effects"][1]["id"] = json!("SupportWrongOwner");
            assert!(ailment_event_profile(gem, &detail, 20).is_none());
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
