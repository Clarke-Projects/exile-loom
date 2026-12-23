//! Build-independent projections over exact gem catalog records.
//!
//! Every action keeps its own costs and reservation. A resource subtotal does
//! not assume activation, minion count, triggering frequency or build buffs.
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Clone, Debug)]
pub struct Cost {
    pub key: String,
    /// Catalog units, including percent and per-minute codes.
    pub base: f64,
    /// Upfront flat Mana after the verified support cost rules only.
    pub mana_with_supports: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Action {
    pub id: String,
    pub name: String,
    pub costs: Vec<Cost>,
    pub spirit: Option<f64>,
    /// Unrounded linked base before character reservation efficiency.
    pub spirit_with_supports: Option<f64>,
    pub per_entity: bool,
}

#[derive(Clone, Debug)]
pub struct Support<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub detail: Option<&'a Value>,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub actions: Vec<Action>,
    pub unavailable_cost: Vec<String>,
    pub unavailable_reservation: Vec<String>,
    pub sources: Vec<String>,
    pub isolated_ward_addition: Option<crate::ward_cost::WardAddition>,
}

#[derive(Default)]
struct Mods {
    multiplier: Option<f64>,
    less: Option<f64>,
    mana_efficiency: f64,
    spirit: f64,
    spirit_multiplier: f64,
    spirit_sources: Vec<String>,
}

#[derive(Deserialize)]
struct ReservationPin {
    schema: u8,
    version: String,
    rows: BTreeMap<String, ReservationRow>,
}

#[derive(Deserialize)]
struct ReservationRow {
    action: String,
    file: String,
    percent: i16,
}

static RESERVATION_PIN: LazyLock<ReservationPin> = LazyLock::new(|| {
    let source: ReservationPin = serde_json::from_str(include_str!("support-reservation.json"))
        .expect("validated PoB2 support reservations");
    assert_eq!((source.schema, source.version.as_str()), (1, "0.26.0"));
    source
});

fn number(value: &Value, max: f64) -> Option<f64> {
    value.as_f64().filter(|x| (0. ..=max).contains(x))
}

/// The unique linking effect, never its independently granted sub-skill.
pub(crate) fn support_effect<'a>(item: &'a Support<'_>) -> Option<&'a Value> {
    let detail = item.detail.filter(|d| d["state"] == "released")?;
    let mut effects = detail["effects"]
        .as_array()?
        .iter()
        .filter(|e| e["supportRules"].is_object());
    let effect = effects.next()?;
    effects.next().is_none().then_some(effect)
}

fn support_mods(report: &mut Report, links: Option<&[Support<'_>]>) -> Mods {
    let mut mods = Mods {
        multiplier: Some(1.0),
        less: Some(1.0),
        spirit_multiplier: 1.0,
        ..Default::default()
    };
    let Some(links) = links else {
        report
            .unavailable_cost
            .push("Link eligibility was not verified".into());
        report
            .unavailable_reservation
            .push("Link eligibility was not verified".into());
        return mods;
    };
    let mut ids = std::collections::BTreeSet::new();
    for link in links {
        let Some(effect) = support_effect(link).filter(|_| ids.insert(link.id)) else {
            report.unavailable_cost.push(link.name.into());
            report.unavailable_reservation.push(link.name.into());
            continue;
        };
        if link
            .detail
            .is_some_and(|d| d.get("sourceRequirements").is_some())
        {
            match number(&effect["sourceReservationMultiplier"], 1_000.).filter(|n| *n > 0.) {
                Some(value) => {
                    mods.spirit_multiplier *= value / 100.;
                    if value != 100. {
                        mods.spirit_sources.push(format!("{}: {value}% Spirit reservation multiplier (exact versioned action {}).",link.name,effect["id"].as_str().unwrap_or("")));
                    }
                }
                None => report.unavailable_reservation.push(link.name.into()),
            }
        } else if let Some(row) = RESERVATION_PIN.rows.get(link.id) {
            if effect["id"] == row.action && (-99..=100).contains(&row.percent) {
                mods.spirit_multiplier *= 1. + f64::from(row.percent) / 100.;
                mods.spirit_sources.push(format!(
                    "{}: {:+}% Spirit reservation multiplier (PoB2 v{} {}, {}).",
                    link.name, row.percent, RESERVATION_PIN.version, row.file, row.action
                ));
            } else {
                report.unavailable_reservation.push(link.name.into());
            }
        } else if RESERVATION_PIN
            .rows
            .values()
            .any(|row| effect["id"] == row.action)
        {
            // A linked action from the overlay may not be relabelled as a
            // different support or silently counted as neutral.
            report.unavailable_reservation.push(link.name.into());
        }
        let member = &effect["static"];
        if let Some(value) = number(&member["cost_multiplier"], 1_000.) {
            mods.multiplier = mods.multiplier.map(|old| old * value / 100.);
            if value != 100. {
                report
                    .sources
                    .push(format!("{}: {value}% support cost multiplier.", link.name));
            }
        } else {
            report.unavailable_cost.push(link.name.into());
        }
        if let Some(value) = number(&member["reservations"]["spirit"], 1_000.) {
            mods.spirit += value;
            if value != 0. {
                mods.spirit_sources
                    .push(format!("{}: {value} additional base Spirit.", link.name));
            }
        } else if !member["reservations"].is_null() {
            report.unavailable_reservation.push(link.name.into());
        }
        if !member["costs"].is_null() {
            report.unavailable_cost.push(link.name.into());
        }
        for line in effect["always"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let text = line.split_whitespace().collect::<Vec<_>>().join(" ");
            const PREFIX: &str = "Metadata/Items/Gems/";
            let recognized = match (link.id.strip_prefix(PREFIX), text.as_str()) {
                (Some("SupportGemInspiration"), "Supported Skills have 30% less Cost") => {
                    mods.less = mods.less.map(|old| old * 0.7);
                    true
                }
                (Some("SupportGemInspirationTwo"), "Supported Skills have 40% less Cost") => {
                    mods.less = mods.less.map(|old| old * 0.6);
                    true
                }
                (_, "Supported Skills have 25% increased Mana Cost Efficiency")
                    if link.id == "Metadata/Items/Gem/SupportGemZenithTwo" =>
                {
                    mods.mana_efficiency += 25.0;
                    true
                }
                _ => false,
            };
            if recognized {
                report.sources.push(format!("{}: {text}.", link.name));
                continue;
            }
            let lower = text.to_ascii_lowercase();
            // Resource-changing prose which is not yet a checked rule must
            // not quietly produce a supposedly final linked Mana cost.
            if lower.contains("cost") {
                report.unavailable_cost.push(link.name.into());
            }
            if lower.contains("reserv") {
                report.unavailable_reservation.push(link.name.into());
            }
        }
    }
    report.unavailable_cost.sort();
    report.unavailable_cost.dedup();
    report.unavailable_reservation.sort();
    report.unavailable_reservation.dedup();
    mods
}

/// A verified free grant remains free only if every linked effect is checked,
/// with no added reservation and no unresolved cost rule. A positive flat
/// cost needs separate grant activation semantics, never inferred per minion.
pub fn free_grant_links_are_free(links: &[Support<'_>]) -> bool {
    let mut report = Report::default();
    let mods = support_mods(&mut report, Some(links));
    report.unavailable_reservation.is_empty() && mods.spirit == 0.
}

/// Exact upfront Mana for an action with verified active scoped modifiers.
pub(crate) fn upfront_mana(
    base: f64,
    links: Option<&[Support<'_>]>,
    less: f64,
    efficiency: f64,
) -> Option<(f64, Vec<String>)> {
    let mut report = Report::default();
    let mods = support_mods(&mut report, Some(links?));
    if !report.unavailable_cost.is_empty() || 1. + (efficiency + mods.mana_efficiency) / 100. <= 0.
    {
        return None;
    }
    let paid = crate::hit_rules::flat_mana(
        base,
        mods.multiplier?,
        mods.less? * less,
        efficiency + mods.mana_efficiency,
    );
    Some((paid, report.sources))
}

pub fn reserves_spirit(effect: &Value) -> bool {
    effect["types"]
        .as_array()
        .is_some_and(|t| t.iter().any(|k| k == "HasReservation"))
        || !effect["static"]["reservations"]["spirit"].is_null()
        || effect["levels"].as_object().is_some_and(|rows| {
            rows.values()
                .any(|row| !row["reservations"]["spirit"].is_null())
        })
}
pub const MANA_FLASK_CHARGES: &str = "ManaFlaskCharges";

/// Read only an unconditional, complete charge-use sentence in a known active
/// action. This base expenditure is separate from ordinary Mana (which can
/// legitimately be zero) and is never run through Mana efficiency.
fn mana_flask_charge_cost(effect: &Value) -> Option<u16> {
    let mut matched = None;
    for line in effect["always"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
    {
        let Some(count) = line
            .strip_prefix("Consumes ")
            .and_then(|line| line.strip_suffix(" Charges from your Mana Flask"))
        else {
            continue;
        };
        if !count.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let count = count.parse::<u16>().ok().filter(|count| *count > 0)?;
        if matched.replace(count).is_some() {
            return None;
        }
    }
    matched
}

pub fn evaluate(detail: &Value, level: Option<u64>, links: Option<&[Support<'_>]>) -> Report {
    let mut report = Report::default();
    let mods = support_mods(&mut report, links);
    report.isolated_ward_addition = crate::ward_cost::isolated_addition(detail, level, links);
    let key = level
        .filter(|x| (1..=40).contains(x))
        .map(|l| l.to_string());
    let effects = detail["effects"].as_array().into_iter().flatten();
    for effect in effects {
        let Some(name) = effect["name"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        // Require an explicit level for a value that varies by level. A
        // standalone static reservation (e.g. Wind Dancer) does not need it.
        let row = key.as_ref().and_then(|k| effect["levels"].get(k));
        if effect["levels"].is_object() && key.is_some() && row.is_none() {
            continue;
        }
        let pinned = &effect["static"];
        let values = |k: &str| row.and_then(|r| r.get(k)).unwrap_or(&pinned[k]);
        let mut costs = values("costs")
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(key, value)| {
                let base = number(value, 1_000_000.)?;
                let mana_with_supports = (key == "Mana"
                    && report.unavailable_cost.is_empty()
                    && (mods.multiplier != Some(1.0)
                        || mods.less != Some(1.0)
                        || mods.mana_efficiency != 0.))
                    .then(|| {
                        crate::hit_rules::flat_mana(
                            base,
                            mods.multiplier.unwrap_or(1.0),
                            mods.less.unwrap_or(1.0),
                            mods.mana_efficiency,
                        )
                    });
                Some(Cost {
                    key: key.clone(),
                    base,
                    mana_with_supports,
                })
            })
            .collect::<Vec<_>>();
        if detail["state"] == "released"
            && row.is_some_and(Value::is_object)
            && let Some(id) = effect["id"].as_str().filter(|id| !id.is_empty())
            && !costs.iter().any(|cost| cost.key == MANA_FLASK_CHARGES)
            && let Some(base) = mana_flask_charge_cost(effect)
        {
            costs.insert(
                0,
                Cost {
                    key: MANA_FLASK_CHARGES.into(),
                    base: f64::from(base),
                    mana_with_supports: None,
                },
            );
            report.sources.push(format!(
                "{id}: base Mana Flask charge consumption from its pinned action. Recharge, effective charge use and activation not modeled."
            ));
        }
        let spirit = number(&values("reservations")["spirit"], 100_000.);
        if costs.is_empty() && spirit.is_none() {
            continue;
        }
        let per_entity = effect["types"]
            .as_array()
            .is_some_and(|types| types.iter().any(|t| t == "MultipleReservation"));
        report.actions.push(Action {
            id: effect["id"].as_str().unwrap_or("").into(),
            name: name.into(),
            costs,
            spirit,
            spirit_with_supports: None,
            per_entity,
        });
    }
    // PoB2 CalcDefence: (base + linked flat) × product of linked
    // multipliers (floored to four decimals), then apply character efficiency.
    // Carry the unrounded linked base so the final reserve rounds once.
    if report.unavailable_reservation.is_empty() && !mods.spirit_sources.is_empty() {
        let n = report.actions.iter().filter(|a| a.spirit.is_some()).count();
        if n == 1
            && let Some(action) = report.actions.iter_mut().find(|a| a.spirit.is_some())
        {
            let factor = (mods.spirit_multiplier * 10_000. + 1e-8).floor() / 10_000.;
            action.spirit_with_supports = action.spirit.map(|value| (value + mods.spirit) * factor);
            report.sources.extend(mods.spirit_sources);
        } else if n > 1 || mods.spirit > 0. {
            report.unavailable_reservation.push(
                "Linked Spirit modifiers could not be assigned to one exact reservation action."
                    .into(),
            );
        }
    }
    if report
        .actions
        .iter()
        .any(|a| a.costs.iter().any(|c| c.mana_with_supports.is_some()))
    {
        report.sources.push("Upfront Mana: checked support multipliers only; excludes character modifiers. Rounding: pinned Path of Building 2 v0.26.0 CalcOffence cost sequence.".into());
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exact_charge_expenditure_is_not_mana_or_an_added_charge_per_hit() {
        let data = |state, lines| {
            json!({"state": state, "effects":[{
                "id":"Active","name":"Flask-throwing skill",
                "always": lines,
                "static":{"costs":{"Mana":0}},
                "levels":{"20":{"effects":[{"set":"Base"},{"set":"Alt"}]}}
            }]})
        };
        let exact = data(
            "released",
            json!(["Consumes 5 Charges from your Mana Flask"]),
        );
        let report = evaluate(&exact, Some(20), Some(&[]));
        let costs = &report.actions[0].costs;
        assert_eq!(costs.len(), 2);
        assert_eq!(
            (costs[0].key.as_str(), costs[0].base),
            (MANA_FLASK_CHARGES, 5.)
        );
        assert_eq!(costs[0].mana_with_supports, None);
        assert_eq!((costs[1].key.as_str(), costs[1].base), ("Mana", 0.));
        assert!(evaluate(&exact, Some(19), Some(&[])).actions.is_empty());
        for invalid in [
            data(
                "unreleased",
                json!(["Consumes 5 Charges from your Mana Flask"]),
            ),
            data(
                "released",
                json!(["Consumes 5 Charges from your Mana Flask if Ignited"]),
            ),
            data(
                "released",
                json!([
                    "Consumes 5 Charges from your Mana Flask",
                    "Consumes 7 Charges from your Mana Flask"
                ]),
            ),
        ] {
            let report = evaluate(&invalid, Some(20), Some(&[]));
            assert_eq!(report.actions[0].costs.len(), 1);
            assert_eq!(report.actions[0].costs[0].key, "Mana");
        }
    }

    #[test]
    fn unrelated_actions_keep_static_reservation_and_level_cost_separate() {
        let detail = json!({"effects":[
            {"name":"Buff","static":{"reservations":{"spirit":30}},
             "levels":{"8":{"effects":[]}}},
            {"name":"Command","levels":{"8":{"costs":{"Mana":37}}}}
        ]});
        let clarity = json!({"state":"released","effects":[
            {"supportRules":{},"static":{"cost_multiplier":100,"reservations":{"spirit":10}}}
        ]});
        let linked = [Support {
            id: "clarity",
            name: "Clarity",
            detail: Some(&clarity),
        }];
        let report = evaluate(&detail, Some(8), Some(&linked));
        assert_eq!(report.actions[0].spirit, Some(30.));
        assert_eq!(report.actions[0].spirit_with_supports, Some(40.));
        assert_eq!(report.actions[1].costs[0].base, 37.);
        assert_eq!(report.actions[1].spirit_with_supports, None);
        let unrelated = evaluate(&detail, None, Some(&[]));
        assert_eq!(unrelated.actions.len(), 1);
        assert_eq!(unrelated.actions[0].spirit, Some(30.));
    }

    #[test]
    fn exact_versioned_support_multiplier_is_not_limited_to_legacy_support_ids() {
        let detail = json!({"effects":[{"id":"summon","name":"Summon","static":{"reservations":{"spirit":40}}}]});
        let mut support = json!({"state":"released","sourceRequirements":{"1":{"level":1}},"effects":[{"id":"SupportCathasBrilliance","supportRules":{},"sourceReservationMultiplier":125,"static":{"cost_multiplier":100}}]});
        let eval = |s: &Value| {
            evaluate(
                &detail,
                Some(1),
                Some(&[Support {
                    id: "Metadata/Items/Gem/SupportGemCathasBrilliance",
                    name: "Catha's Brilliance",
                    detail: Some(s),
                }]),
            )
        };
        assert_eq!(eval(&support).actions[0].spirit_with_supports, Some(50.));
        support["effects"][0]["sourceReservationMultiplier"] = json!(null);
        assert!(eval(&support).actions[0].spirit_with_supports.is_none());
        support["effects"][0]["sourceReservationMultiplier"] = json!(100);
        let neutral = eval(&support);
        assert!(neutral.unavailable_reservation.is_empty());
        assert_eq!(neutral.actions[0].spirit, Some(40.));
        assert!(neutral.actions[0].spirit_with_supports.is_none());
    }

    #[test]
    fn exact_spirit_multipliers_blend_with_flat_then_efficiency_rounds_once() {
        let detail = json!({"effects":[
            {"id":"summon","name":"Summon","static":{"reservations":{"spirit":45}},
             "types":["MultipleReservation"]},
            {"id":"command","name":"Command","static":{"costs":{"Mana":37}}}
        ]});
        let support = |id| {
            json!({"state":"released","effects":[
                {"id":id,"supportRules":{},"static":{"cost_multiplier":100}}]})
        };
        let essence = support("SupportEssenceHarvestPlayer");
        let hulking = support("SupportHulkingMinionsPlayer");
        let add = json!({"state":"released","effects":[{"supportRules":{},
            "static":{"cost_multiplier":100,"reservations":{"spirit":5}}}]});
        let links = [
            Support {
                id: "Metadata/Items/Gems/SupportGemEssenceHarvest",
                name: "Essence Harvest",
                detail: Some(&essence),
            },
            Support {
                id: "Metadata/Items/Gem/SupportGemEnormity",
                name: "Hulking Minions",
                detail: Some(&hulking),
            },
            Support {
                id: "flat",
                name: "Flat Spirit",
                detail: Some(&add),
            },
        ];
        let report = evaluate(&detail, Some(30), Some(&links));
        assert!(report.unavailable_reservation.is_empty());
        assert_eq!(report.actions[0].spirit, Some(45.));
        assert!(report.actions[0].per_entity);
        let linked = report.actions[0].spirit_with_supports.unwrap();
        assert!((linked - 71.5).abs() < 1e-8);
        // No intermediate rounding: 71.5 / 1.25 pays 57; prematurely
        // rounding 71.5 to 72 would pay 58 per entity.
        assert_eq!(crate::spirit::reserved_each(linked, 25.), Some(57.));
        assert_eq!(report.actions[1].spirit_with_supports, None);
        assert_eq!(report.actions[1].costs[0].mana_with_supports, None);
        assert_eq!(report.actions[1].costs[0].base, 37.);
        assert!(
            report
                .sources
                .iter()
                .any(|line| line.contains("+10% Spirit"))
        );
        assert!(
            report
                .sources
                .iter()
                .any(|line| line.contains("+30% Spirit"))
        );
        let unlinked = evaluate(&detail, Some(30), Some(&[]));
        assert_eq!(unlinked.actions[0].spirit_with_supports, None);

        let old = evaluate(&detail, Some(30), Some(&links[..1]));
        let bumped = old.actions[0].spirit_with_supports.unwrap();
        assert!((bumped - 49.5).abs() < 1e-8);
        assert_eq!(crate::spirit::reserved_each(bumped, 30.), Some(38.));
        let dialla = support("SupportDiallasDesirePlayer");
        let discount = Support {
            id: "Metadata/Items/Gem/SupportGemDiallasDesire",
            name: "Dialla's Desire",
            detail: Some(&dialla),
        };
        let lower = evaluate(&detail, Some(30), Some(&[discount]));
        assert_eq!(lower.actions[0].spirit_with_supports, Some(40.5));
    }

    #[test]
    fn false_identity_and_multiple_reservation_ownership_fail_closed() {
        let detail = json!({"effects":[
            {"name":"Buff","static":{"reservations":{"spirit":20}}},
            {"name":"Buff2","static":{"reservations":{"spirit":30}}}
        ]});
        let known = json!({"state":"released","effects":[{"id":"SupportEssenceHarvestPlayer",
            "supportRules":{},"static":{"cost_multiplier":100}}]});
        let mut link = Support {
            id: "Metadata/Items/Gems/SupportGemEssenceHarvest",
            name: "Essence Harvest",
            detail: Some(&known),
        };
        let report = evaluate(&detail, Some(20), Some(&[link.clone()]));
        assert!(!report.unavailable_reservation.is_empty());
        assert!(
            report
                .actions
                .iter()
                .all(|a| a.spirit_with_supports.is_none())
        );
        let mut changed = known.clone();
        changed["effects"][0]["id"] = "SupportFiction".into();
        link.detail = Some(&changed);
        let report = evaluate(&detail, Some(20), Some(&[link]));
        assert_eq!(report.unavailable_reservation, ["Essence Harvest"]);
        assert!(
            report
                .actions
                .iter()
                .all(|a| a.spirit_with_supports.is_none())
        );
    }

    #[test]
    fn reads_unique_support_cost_effect_and_refuses_unverified_conversion() {
        let skill = json!({"effects":[{"name":"Any spell","levels":{"10":{"costs":{"Mana":37,"ManaPerMinute":81}}}}]});
        let boost = json!({"state":"released","effects":[
            {"supportRules":{},"static":{"cost_multiplier":120}},
            {"name":"Triggered skill","static":{"cost_multiplier":999}}]});
        let efficiency = json!({"state":"released","effects":[
            {"supportRules":{},"static":{"cost_multiplier":100},"always":["Supported Skills have 40% less Cost"]}]});
        let links = [
            Support {
                id: "boost",
                name: "Boost",
                detail: Some(&boost),
            },
            Support {
                id: "Metadata/Items/Gems/SupportGemInspirationTwo",
                name: "Efficiency II",
                detail: Some(&efficiency),
            },
        ];
        let report = evaluate(&skill, Some(10), Some(&links));
        assert_eq!(report.actions[0].costs[0].mana_with_supports, Some(27.));
        assert_eq!(report.actions[0].costs[1].mana_with_supports, None);
        let conversion = json!({"state":"released","effects":[
            {"supportRules":{},"static":{"cost_multiplier":100},"always":["Supported Skills have Mana Costs Converted to Life Costs"]}]});
        let links = [
            links[0].clone(),
            Support {
                id: "convert",
                name: "Convert",
                detail: Some(&conversion),
            },
        ];
        let report = evaluate(&skill, Some(10), Some(&links));
        assert_eq!(report.actions[0].costs[0].mana_with_supports, None);
        assert_eq!(report.unavailable_cost, ["Convert"]);
    }
}
