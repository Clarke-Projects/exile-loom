//! Shared Character Stats rules. The two input adapters independently attest
//! which modifiers are known; this scorer neither guesses a roll nor infers a
//! campaign penalty from character level.

pub(crate) const ATTRS: [&str; 3] = ["strength", "dexterity", "intelligence"];
const ELEMENTS: [&str; 4] = ["fire", "cold", "lightning", "chaos"];
pub(crate) const BASE_RESISTANCE_CAP: i64 = 75;
const HARD_RESISTANCE_CAP: i64 = 90;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Modifiers {
    pub flat: [i64; 3],
    pub increased: [i64; 3],
    pub resistance: [i64; 4],
    /// Increases or reductions to the base cap, not the cap itself.
    pub maximum_resistance: [i64; 4],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Resistance {
    pub uncapped: [i64; 2],
    pub cap: [i64; 2],
    pub effective: [i64; 2],
}

pub(crate) fn attr(name: &str) -> Option<usize> {
    ATTRS.iter().position(|a| *a == name)
}

fn add_attributes(dst: &mut [i64; 3], keys: &str, value: i64) -> bool {
    if keys == "all attributes" {
        dst.iter_mut().for_each(|n| *n += value);
    } else {
        // Check the entire term before counting any contribution.
        let Some(indices) = keys.split(" and ").map(attr).collect::<Option<Vec<_>>>() else {
            return false;
        };
        let mut applied = [false; 3];
        for i in indices {
            if !applied[i] {
                dst[i] += value;
                applied[i] = true;
            }
        }
    }
    true
}

impl Modifiers {
    fn add_resistance(&mut self, keys: &str, maximum: bool, value: i64) -> bool {
        let target = if maximum {
            &mut self.maximum_resistance
        } else {
            &mut self.resistance
        };
        if matches!(keys, "all elemental" | "all_elements") {
            target[..3].iter_mut().for_each(|n| *n += value);
        } else if let Some(i) = ELEMENTS.iter().position(|e| *e == keys) {
            target[i] += value;
        } else {
            return false;
        }
        true
    }

    pub(crate) fn typed_attribute(&mut self, id: &str, value: i64) -> bool {
        if !(-1_000_000..=1_000_000).contains(&value) {
            return false;
        }
        if id == "additional_all_attributes" {
            return add_attributes(&mut self.flat, "all attributes", value);
        }
        if let Some(i) = id.strip_prefix("additional_").and_then(attr) {
            self.flat[i] += value;
        } else if let Some(i) = id.strip_suffix("_+%").and_then(attr) {
            self.increased[i] += value;
        } else {
            return false;
        }
        true
    }

    pub(crate) fn typed(&mut self, id: &str, value: i64) -> bool {
        if !(-1_000_000..=1_000_000).contains(&value) {
            return false;
        }
        if self.typed_attribute(id, value) {
            return true;
        }
        match id {
            "base_resist_all_elements_%" => {
                return self.add_resistance("all elemental", false, value);
            }
            "additional_maximum_all_elemental_resistances_%" => {
                return self.add_resistance("all elemental", true, value);
            }
            _ => {}
        }
        if let Some(keys) = id
            .strip_prefix("base_")
            .and_then(|s| s.strip_suffix("_damage_resistance_%"))
        {
            let maximum = keys.strip_prefix("maximum_");
            return self.add_resistance(maximum.unwrap_or(keys), maximum.is_some(), value);
        }
        false
    }

    pub(crate) fn passive_attributes(&mut self, line: &str) -> bool {
        let lower = line.trim().to_ascii_lowercase();
        passive_fields(&lower)
            .is_some_and(|(value, percent, effect)| self.attribute_fields(value, percent, effect))
    }

    fn attribute_fields(&mut self, value: i64, percent: bool, effect: &str) -> bool {
        if !percent {
            return effect
                .strip_prefix("to ")
                .is_some_and(|target| add_attributes(&mut self.flat, target, value));
        }
        let term = effect
            .strip_prefix("increased ")
            .map(|s| (s, value))
            .or_else(|| effect.strip_prefix("reduced ").map(|s| (s, -value)));
        if let Some((term, delta)) = term {
            let target = if term == "attributes" {
                "all attributes"
            } else {
                term
            };
            return add_attributes(&mut self.increased, target, delta);
        }
        false
    }

    pub(crate) fn passive(&mut self, line: &str) -> bool {
        let lower = line.trim().to_ascii_lowercase();
        let Some((value, percent, effect)) = passive_fields(&lower) else {
            return false;
        };
        if self.attribute_fields(value, percent, effect) {
            return true;
        }
        if percent
            && let Some(target) = effect.strip_prefix("to ")
            && let Some(target) = target
                .strip_suffix(" resistances")
                .or_else(|| target.strip_suffix(" resistance"))
        {
            if target == "all maximum elemental" {
                return self.add_resistance("all elemental", true, value);
            }
            let maximum = target.strip_prefix("maximum ");
            return self.add_resistance(maximum.unwrap_or(target), maximum.is_some(), value);
        }
        false
    }
}

fn passive_fields(lower: &str) -> Option<(i64, bool, &str)> {
    let (number, effect) = lower.split_once(' ')?;
    let value = number.trim_end_matches('%').parse::<i64>().ok()?;
    (-1000..=1000)
        .contains(&value)
        .then_some((value, number.ends_with('%'), effect))
}

pub(crate) fn scale(base: i64, percent: i64) -> i64 {
    let n = i128::from(base.max(0)) * (100 + i128::from(percent)).max(0) / 100;
    i64::try_from(n).unwrap_or(i64::MAX)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Core {
    pub attributes: [[i64; 2]; 3],
    pub resistances: [Resistance; 4],
}

/// Each endpoint comes from the same verified attribution inputs, with the
/// selected endpoint for any verified item-roll range. A scalar adapter
/// supplies the same input twice. Unknown modifiers never become ranges here.
pub(crate) fn project([low, high]: [Modifiers; 2]) -> Core {
    let attributes = std::array::from_fn(|i| {
        let a = scale(low.flat[i], low.increased[i]);
        let b = scale(high.flat[i], high.increased[i]);
        [a.min(b), a.max(b)]
    });
    let resistances = std::array::from_fn(|i| {
        let uncapped = [low.resistance[i], high.resistance[i]];
        let cap = [low.maximum_resistance[i], high.maximum_resistance[i]]
            .map(|n| (BASE_RESISTANCE_CAP + n).min(HARD_RESISTANCE_CAP));
        let effective = [uncapped[0].min(cap[0]), uncapped[1].min(cap[1])];
        Resistance {
            uncapped,
            cap,
            effective,
        }
    });
    Core {
        attributes,
        resistances,
    }
}

#[cfg(test)]
mod tests {
    use crate::{campaign::Totals, draft_sheet, recovery, requirements};
    use serde_json::json;

    #[test]
    fn exact_snapshot_and_draft_agree_and_neither_guesses_a_roll() {
        let options = requirements::Options {
            elemental_penalty: 0,
            campaign_attributes: [5, 0, 0],
            campaign_resistances: [10, 0, 0, 0],
        };
        let alloc: [(String, Vec<String>); 1] = [(
            "Practice".into(),
            vec![
                "20% increased Attributes".into(),
                "+5 to Strength and Intelligence".into(),
                "+5% to all Elemental Resistances".into(),
                "+5% to maximum Fire Resistance".into(),
            ],
        )];
        let stats = json!([
            ["additional_intelligence", 12, "+12 to Intelligence"],
            [
                "base_fire_damage_resistance_%",
                80,
                "+80% to Fire Resistance"
            ],
            [
                "base_maximum_fire_damage_resistance_%",
                20,
                "+20% to maximum Fire Resistance"
            ]
        ]);
        let mut snapshot = crate::planned();
        snapshot["tree"] = json!([
            {"id":"test-choice","name":"Attribute","kind":"attribute","attribute":"Strength","stats":["+5 to any Attribute"]},
            {"id":"test-practice","name":"Practice","stats":alloc[0].1},
        ]);
        snapshot["instill"] = serde_json::Value::Null;
        snapshot["items"] = json!([{
            "id":"Metadata/Items/Amulets/FourAmulet6","slot":"amulet","stats":stats
        }]);
        let draft_passives = [draft_sheet::PassiveInput {
            id: "practice".into(),
            name: alloc[0].0.clone(),
            stats: alloc[0].1.clone(),
        }];
        let draft = draft_sheet::evaluate(draft_sheet::Input {
            class: [7, 7, 15],
            level: Some(60),
            chosen: [5, 0, 0],
            unassigned: 0,
            ordinary: &draft_passives,
            campaign: Totals {
                attributes: options.campaign_attributes,
                resistances: options.campaign_resistances,
                ..Default::default()
            },
            mana_from_one_sixth_of_life: false,
            gear: crate::skill_system::GearContext::from_recorded(&[
                json!({"slot":"amulet","craft_exact":true,"craft_stats":stats}),
            ]),
        })
        .unwrap();
        let snapshot_exact = requirements::evaluate(&snapshot, options).unwrap();
        assert_eq!(draft.attributes, [26, 8, 38]);
        assert_eq!(
            snapshot_exact.attributes,
            draft.attributes.map(|value| [value; 2])
        );
        assert_eq!(
            snapshot_exact.resistances.map(|r| r.uncapped[0]),
            draft.resistance_contributions
        );
        let fire = snapshot_exact.resistances[0];
        assert_eq!(
            (fire.uncapped, fire.cap, fire.effective),
            ([95; 2], [90; 2], [90; 2])
        );
        assert_eq!(draft.max_resistance_contributions[0], 25);

        // The known base implicit is a range, not a chosen ring roll.
        snapshot["items"].as_array_mut().unwrap().push(json!({
            "id":"Metadata/Items/Rings/FourRing6","slot":"ring1","stats":[]
        }));
        let ranged = requirements::evaluate(&snapshot, options).unwrap();
        assert_eq!(ranged.resistances[3].uncapped, [7, 13]);
        assert_eq!(ranged.resistances[3].effective, [7, 13]);
    }

    #[test]
    fn recorded_mana_sources_work_identically_on_both_build_formats() {
        let campaign = Totals {
            mana_regeneration_increased: 25,
            ..Default::default()
        };
        let mut passive = [(
            "Training".into(),
            vec![
                "20% increased Mana Regeneration Rate".into(),
                "+5 to Strength and Intelligence".into(),
                "20% increased Attributes".into(),
            ],
        )];
        let stats = json!([
            ["base_maximum_mana", 20, "+20 to maximum Mana"],
            [
                "base_mana_regeneration_rate_per_minute",
                120,
                "Regenerate 2 Mana per second"
            ],
            [
                "mana_recovery_rate_+%",
                -10,
                "10% reduced Mana Recovery Rate"
            ]
        ]);
        let mut snapshot = crate::planned();
        snapshot["level"] = json!(60);
        snapshot["gems"] = json!([]);
        snapshot["instill"] = serde_json::Value::Null;
        snapshot["items"] = json!([{
            "id":"Metadata/Items/Amulets/FourAmulet6","slot":"amulet","stats":stats
        }]);
        let gear = [json!({"slot":"amulet","craft_exact":true,"craft_stats":stats})];
        let assert_rate = |passive: &[(String, Vec<String>)],
                           snapshot: &mut serde_json::Value,
                           expected: f64| {
            snapshot["tree"] = json!([{"id":"test-node","name":"Training", "stats":passive[0].1}]);
            let draft_passives = [draft_sheet::PassiveInput {
                id: "test-node".into(),
                name: passive[0].0.clone(),
                stats: passive[0].1.clone(),
            }];
            let draft = draft_sheet::evaluate(draft_sheet::Input {
                class: [7, 7, 15],
                level: Some(60),
                chosen: [0; 3],
                unassigned: 0,
                ordinary: &draft_passives,
                campaign,
                mana_from_one_sixth_of_life: false,
                gear: crate::skill_system::GearContext::from_recorded(&gear),
            })
            .unwrap();
            let saved = recovery::evaluate_with_campaign(
                snapshot,
                recovery::RecoveryOptions::default(),
                campaign,
            )
            .unwrap();
            assert_eq!(draft.known_mana, Some(338));
            assert_eq!(draft.known_mana_regen, Some(expected));
            assert_eq!(saved.mana_regen, [expected; 2]);
        };
        assert_rate(&passive, &mut snapshot, 21.0);
        passive[0].1.push("No inherent Mana Regeneration".into());
        assert_rate(&passive, &mut snapshot, 2.7);
        passive[0].1.push("You cannot Regenerate Mana".into());
        assert_rate(&passive, &mut snapshot, 0.0);
    }
    #[test]
    fn exact_soulless_form_resource_contribution_is_shared_and_needs_known_life() {
        let official_lines = [
            "10% of Damage taken bypasses [EnergyShield|Energy Shield]",
            "No inherent Mana Regeneration",
            "Regenerate Mana equal to 6% of maximum Life per second",
        ];
        let draft_node = || draft_sheet::PassiveInput {
            id: "33570".into(),
            name: "Soulless Form".into(),
            stats: official_lines.map(str::to_owned).to_vec(),
        };
        let campaign = Totals {
            maximum_life_flat: 540,
            ..Default::default()
        };
        let draft = |ordinary, level, unassigned| {
            draft_sheet::evaluate(draft_sheet::Input {
                class: [7, 7, 15],
                level,
                chosen: [0; 3],
                unassigned,
                ordinary,
                campaign,
                mana_from_one_sixth_of_life: false,
                gear: crate::skill_system::GearContext::from_recorded(&[]),
            })
        };
        let rows = [draft_node()];
        let sheet = draft(&rows, Some(100), 0).unwrap();
        assert_eq!(sheet.known_life, Some(1770));
        assert_eq!(sheet.known_mana_regen, Some(106.2));
        assert!(
            sheet
                .sources
                .iter()
                .any(|source| source.contains("106.2/s base (6% of 1770 Life)"))
        );
        assert!(
            sheet
                .omitted_passives
                .iter()
                .any(|source| source.text.contains("bypasses"))
        );
        assert_eq!(draft(&rows, None, 0).unwrap().known_mana_regen, None);
        let incomplete = draft(&rows, Some(100), 1).unwrap();
        assert_eq!(incomplete.known_mana_regen, None);
        assert!(
            incomplete
                .sources
                .iter()
                .any(|source| source.contains("maximum Life is unknown"))
        );
        assert!(draft(&[draft_node(), draft_node()], Some(100), 0).is_err());

        // The legacy snapshot engine remains gated to its reviewed schema.
        // Replay the exact stat line in a neutral fixture of that format.
        let mut snapshot = crate::planned();
        snapshot["level"] = json!(100);
        snapshot["items"] = json!([]);
        snapshot["gems"] = json!([]);
        snapshot["instill"] = serde_json::Value::Null;
        snapshot["tree"] = json!([{"id":"33570","name":"Soulless Form","stats":official_lines}]);
        let saved =
            recovery::evaluate_with_campaign(&snapshot, Default::default(), campaign).unwrap();
        assert_eq!(saved.maximum_life, 1770.);
        assert_eq!(saved.mana_regen, [106.2; 2]);
        assert!(
            saved
                .applied_passives
                .contains(&("33570".into(), official_lines[2].into()))
        );
        let duplicate = snapshot["tree"][0].clone();
        snapshot["tree"].as_array_mut().unwrap().push(duplicate);
        assert!(recovery::evaluate_with_campaign(&snapshot, Default::default(), campaign).is_err());
    }
}
