//! Headless snapshot adapter for the shared group evaluator. Drafts already
//! supply the same exact-ID calculation inputs from their selected loadout.
use calc::damage::{Actor, Basis, PartReport, SkillReport};
use serde_json::Value;

fn array(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

pub fn evaluate_snapshot_groups(
    data: &Value,
    root: &std::path::Path,
    options: calc::minions::MinionOptions,
) -> Vec<SkillReport> {
    catalog_groups(data, calc::damage::evaluate(data, options), root)
}

fn snapshot_skill_equipment(items: Vec<Value>) -> Vec<Value> {
    items
        .into_iter()
        .map(|mut row| {
            // Snapshot stats are independently checked against the pinned rolls.
            // Do not also read catalog implicits: the exact rows already carry the
            // snapshot's selected stats.
            row["catalog_base_units"] = Value::Bool(true);
            row["craft_exact"] = Value::Bool(true);
            row["craft_stats"] = std::mem::take(&mut row["stats"]);
            row
        })
        .collect::<Vec<_>>()
}

/// Keep the independently reviewed advanced reports until their mechanics
/// are available to both representations. Ordinary groups consume the exact
/// same level/link/gear/passive calculator as the draft editor.
fn catalog_groups(
    data: &Value,
    mut reports: Vec<SkillReport>,
    root: &std::path::Path,
) -> Vec<SkillReport> {
    use calc::catalog_skill::{Activity, IntrinsicDamage};
    use calc::damage::DpsKind;
    let catalog = builds::drafts::Catalog::new(root);
    let Ok(items) = calc::checked_snapshot_equipment(data) else {
        return reports;
    };
    let equipment = snapshot_skill_equipment(items);
    let nodes = array(&data["tree"])
        .iter()
        .filter_map(|row| {
            Some((
                row["name"].as_str()?.to_owned(),
                array(&row["stats"])
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            ))
        })
        .collect::<Vec<_>>();
    let passives = calc::skill_modifiers::HitModifiers::from_passives(&nodes);
    let groups = array(&data["gems"]);
    for group in groups {
        let Some(id) = group["id"].as_str() else {
            continue;
        };
        if reports.iter().any(|r| r.group_id == id)
            || groups
                .iter()
                .filter(|candidate| candidate["id"] == id)
                .count()
                != 1
        {
            continue;
        }
        let Some(level) = group["lv"].as_u64().filter(|n| (1..=20).contains(n)) else {
            continue;
        };
        let Some(name) = catalog.gem_label(id, false) else {
            continue;
        };
        let Some(detail) = catalog.skill_detail(id) else {
            continue;
        };
        let ids = array(&group["links"])
            .iter()
            .map(|link| link["id"].as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>();
        let verified_links = ids.as_ref().and_then(|ids| {
            let slot = loadout::Draft::from_json(
                &serde_json::json!({"schema": 1, "gear": {}, "skills": [{"gem": id, "supports": ids}]}),
                &catalog,
            ).ok()?;
            slot.validate(&catalog).ok()?.is_empty().then_some(ids)
        });
        let exact = verified_links
            .into_iter()
            .flatten()
            .map(|id| {
                (
                    id,
                    catalog.gem_label(id, true).unwrap_or_else(|| id.clone()),
                    catalog.support_detail(id),
                )
            })
            .collect::<Vec<_>>();
        let links = exact
            .iter()
            .map(|(id, name, detail)| calc::skill_resources::Support {
                id,
                name,
                detail: detail.as_ref(),
            })
            .collect::<Vec<_>>();
        let result = calc::skill_system::evaluate_group(
            id,
            calc::skill_system::Input {
                detail: &detail,
                base: level,
                equipment: &equipment,
                links: verified_links.is_some().then_some(&links),
                passives: &passives,
            },
        );
        let draw_catalog = result.prefers_catalog();
        let mut report = if !draw_catalog {
            let Ok(report) = result.damage else { continue };
            report
        } else {
            let checked = result.catalog;
            let mut sources = checked.rank.sources;
            sources.extend(passives.sources().iter().cloned());
            let parts = checked.parts.into_iter().filter_map(|row| {
                if !matches!(row.activity, Activity::Spell | Activity::Attack) { return None; }
                let (minimum, maximum, note, dps, dps_kind, kind) = match row.amount {
                    IntrinsicDamage::Hit { element, low, high } => {
                        if let Some([a,b]) = row.passive_hit_subtotal {
                            (a,b,format!("Pinned {element:?} hit with verified passive modifiers ({low:.2}–{high:.2} base)."),None,None,Basis::DraftSubtotal)
                        } else {
                            (low,high,format!("Pinned {element:?} base hit."),None,None,Basis::BaseReference)
                        }
                    }
                    IntrinsicDamage::DamageOverTime { element, per_second } => (
                        per_second, per_second, format!("Pinned intrinsic {element:?} damage over time."),
                        Some(per_second), Some(DpsKind::BaseDamageOverTime), Basis::BaseReference,
                    ),
                    IntrinsicDamage::BaseContribution { .. } => return None,
                };
                let part = if row.component == row.action { row.action } else { format!("{} · {}", row.action, row.component) };
                Some(PartReport {
                    name: part, minimum, maximum, average: None, dps, dps_kind, rate: None,
                    rate_kind: None, mana_per_use: None, crit_chance: None, crit_bonus: None, kind,
                    note: Some(note),
                })
            }).collect::<Vec<_>>();
            if parts.is_empty() {
                continue;
            }
            sources.push(
                "Pinned catalog subtotals; effects without a verified action rule are not modeled."
                    .into(),
            );
            SkillReport {
                group_id: id.into(),
                name,
                actor: Actor::Player,
                effective_level: checked.rank.effective,
                count: None,
                parts,
                sources,
            }
        };
        if verified_links.is_none() && !array(&group["links"]).is_empty() {
            report
                .sources
                .push("Unverified support links are excluded from this calculation.".into());
        }
        reports.push(report);
    }
    reports
}

#[cfg(test)]
mod shared_calculation_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn snapshot_and_shared_group_agree_on_exact_gear_passives_and_gem_identity() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let catalog = builds::drafts::Catalog::new(&root);
        let id = "Metadata/Items/Gem/SkillGemEntangle";
        let detail = catalog.skill_detail(id).expect("pinned Entangle");
        let mut snapshot = calc::planned();
        snapshot["gems"] = json!([{"id":id,"name":"Entangle","lv":10,"links":[]}]);
        snapshot["tree"] = json!([{"id":"4739","name":"Spell and Minion Damage","stats":["10% increased Spell Damage"]}]);
        let gear = snapshot_skill_equipment(calc::checked_snapshot_equipment(&snapshot).unwrap());
        let passive = calc::skill_modifiers::HitModifiers::from_passives(&[(
            "Spell and Minion Damage".into(),
            vec!["10% increased Spell Damage".into()],
        )]);
        let shared = calc::skill_system::evaluate_group(
            id,
            calc::skill_system::Input {
                detail: &detail,
                base: 10,
                equipment: &gear,
                links: Some(&[]),
                passives: &passive,
            },
        )
        .damage
        .unwrap();
        let result = catalog_groups(&snapshot, vec![], &root);
        let lookup = &result;
        assert_eq!(lookup.len(), 1);
        assert_eq!(lookup[0].effective_level, 17); // Verified +4 wand and +3 amulet.
        assert_eq!(lookup[0].effective_level, shared.effective_level);
        assert_eq!(lookup[0].parts[0].dps, shared.parts[0].dps);
        assert!(lookup[0].parts[0].dps.unwrap() > 0.0);
        assert_eq!(lookup[0].group_id, id);
        let cold = "Metadata/Items/Gems/SupportGemColdInfusion";
        snapshot["gems"][0]["links"] = json!([{"id": cold}]);
        let linked = catalog_groups(&snapshot, vec![], &root);
        assert!(linked[0].parts[0].dps.unwrap() > lookup[0].parts[0].dps.unwrap());
        snapshot["gems"][0]["links"] = json!([{"id":cold},{"id":cold}]);
        let illegal = catalog_groups(&snapshot, vec![], &root);
        assert_eq!(illegal[0].parts[0].dps, lookup[0].parts[0].dps);
        snapshot["gems"][0]["links"] = json!([]);
        snapshot["tree"] = json!([]);
        let no_passive = catalog_groups(&snapshot, vec![], &root);
        assert!(no_passive[0].parts[0].dps.unwrap() < lookup[0].parts[0].dps.unwrap());
        snapshot["items"][0]["stats"][0][1] = json!(999);
        assert!(catalog_groups(&snapshot, vec![], &root).is_empty());
    }
}
