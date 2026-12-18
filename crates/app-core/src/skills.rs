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
    catalog_groups(
        data,
        calc::damage::evaluate_actor_groups(data, options),
        root,
    )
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

/// Player groups consume the same level/link/gear/passive calculator as
/// the draft editor. Non-player actors retain separate reports.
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
                row["id"].as_str()?.to_owned(),
                row["name"].as_str()?.to_owned(),
                array(&row["stats"])
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            ))
        })
        .collect::<Vec<_>>();
    let passives = calc::skill_modifiers::HitModifiers::from_allocated(
        nodes
            .iter()
            .map(|(id, name, lines)| (id.as_str(), name.as_str(), lines.as_slice())),
    );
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
            .filter(|link| !link.is_null())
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
    #[test]
    fn exact_snapshot_replays_the_advanced_spell_through_the_shared_group() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let snapshot = calc::planned();
        let expected = calc::evaluate(&snapshot).unwrap();
        let reports = evaluate_snapshot_groups(&snapshot, &root, Default::default());
        let shared = reports
            .iter()
            .find(|r| r.group_id == "Metadata/Items/Gem/SkillGemEntangle")
            .unwrap();
        let p = &shared.parts[0];
        assert_eq!(shared.effective_level, expected.effective);
        assert_eq!([p.minimum, p.maximum], [expected.low, expected.high]);
        assert!((p.dps.unwrap() - expected.dps).abs() < 1e-8);
        assert_eq!(p.mana_per_use, Some(expected.mana_per_cast));
        assert!(shared.parts[1].dps.is_none());
    }
    #[test]
    fn plant_scope_follows_the_action_and_a_real_passive_change_not_snapshot_class() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let mut snapshot = calc::planned();
        let id = "Metadata/Items/Gem/SkillGemEntangle";
        let dps = |data: &Value| {
            evaluate_snapshot_groups(data, &root, Default::default())
                .into_iter()
                .find(|report| report.group_id == id)
                .unwrap()
                .parts[0]
                .dps
                .unwrap()
        };
        let original = dps(&snapshot);
        snapshot["character_class"] = json!("Shadow");
        snapshot["ascendancy"] = json!("Assassin");
        assert_eq!(dps(&snapshot), original);
        snapshot["tree"]
            .as_array_mut()
            .unwrap()
            .retain(|node| node["id"] != "49363");
        assert!(dps(&snapshot) < original);
        let without = dps(&snapshot);
        snapshot["tree"].as_array_mut().unwrap().push(json!({
            "id": "49364", "name": "Unverified", "stats": [
                "Storm and Plant Spells: • deal 50% more damage • cost 50% less • have 75% less duration"
            ]
        }));
        assert_eq!(dps(&snapshot), without);
    }
    #[test]
    fn reviewed_player_spells_match_reference_and_keep_overgrown_separate() {
        use calc::spell_parts::PlayerSpell::{ThrashingVines, Thunderstorm};
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let snapshot = calc::planned();
        let reports = evaluate_snapshot_groups(&snapshot, &root, Default::default());
        for (oracle, id) in [
            (ThrashingVines, "Metadata/Items/Gem/SkillGemThrashingVines"),
            (Thunderstorm, "Metadata/Items/Gems/SkillGemThunderstorm"),
        ] {
            let expected = calc::spell_parts::evaluate(&snapshot, oracle).unwrap();
            let report = reports
                .iter()
                .find(|r| r.group_id == id && r.actor == Actor::Player)
                .unwrap();
            let base = &report.parts[0];
            assert_eq!(report.effective_level, expected.effective_level);
            assert_eq!(
                [base.minimum, base.maximum],
                [expected.normal.total.low, expected.normal.total.high],
                "{id} {report:#?}"
            );
            assert!((base.average.unwrap() - expected.normal.expected_average).abs() < 1e-8);
            assert_eq!(base.mana_per_use, Some(expected.mana_per_use as f64));
            assert!(
                report
                    .parts
                    .iter()
                    .all(|p| p.dps.is_none() && p.rate.is_none())
            );
            if let Some(overgrown) = expected.overgrown {
                let part = &report.parts[1];
                assert_eq!(
                    [part.minimum, part.maximum],
                    [overgrown.total.low, overgrown.total.high]
                );
                assert!(part.mana_per_use.is_none());
            }
        }
    }
    #[test]
    fn reviewed_player_spell_changes_follow_inputs_not_character_class() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let mut snapshot = calc::planned();
        let id = "Metadata/Items/Gems/SkillGemThunderstorm";
        let report = |data: &Value| {
            evaluate_snapshot_groups(data, &root, Default::default())
                .into_iter()
                .find(|r| r.group_id == id && r.actor == Actor::Player)
                .unwrap()
        };
        let expected = report(&snapshot);
        snapshot["character_class"] = json!("Sorceress");
        snapshot["ascendancy"] = json!("Stormweaver");
        let after = report(&snapshot);
        assert_eq!(expected.parts[0].average, after.parts[0].average);
        assert_eq!(expected.parts[0].mana_per_use, after.parts[0].mana_per_use);
        snapshot["tree"]
            .as_array_mut()
            .unwrap()
            .retain(|n| n["id"] != "49363");
        let no_wildsurge = report(&snapshot);
        assert!(no_wildsurge.parts[0].average.unwrap() < after.parts[0].average.unwrap());
        assert!(no_wildsurge.parts[0].mana_per_use.unwrap() > after.parts[0].mana_per_use.unwrap());
        let group = snapshot["gems"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|g| g["id"] == id)
            .unwrap();
        let first = group["links"][0].clone();
        group["links"].as_array_mut().unwrap().push(first);
        let invalid = report(&snapshot);
        assert!(invalid.parts[0].mana_per_use.is_none());
        assert!(
            invalid
                .sources
                .iter()
                .any(|s| s.contains("Unverified support links"))
        );
    }
    #[test]
    fn named_spell_components_keep_area_infusion_and_channelled_mana_separate() {
        use calc::{
            skill_modifiers::HitModifiers,
            skill_resources::Support,
            skill_system::{Input, evaluate_group},
        };
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let catalog = builds::drafts::Catalog::new(&root);
        let support = "Metadata/Items/Gems/SupportGemConcentratedEffect";
        let support_detail = catalog.support_detail(support).unwrap();
        let links = [Support {
            id: support,
            name: "Concentrated Area",
            detail: Some(&support_detail),
        }];
        let passives = HitModifiers::default();
        for (id, amounts, labels) in [
            (
                "Metadata/Items/Gem/SkillGemFireball",
                [[266., 399.], [346., 519.]],
                &["Projectile", "Explosion", "Firebolts"][..],
            ),
            (
                "Metadata/Items/Gem/SkillGemBonestorm",
                [[116., 175.], [116., 174.]],
                &["Projectile", "Explosion"][..],
            ),
        ] {
            let detail = catalog.skill_detail(id).unwrap();
            let result = evaluate_group(
                id,
                Input {
                    detail: &detail,
                    base: 20,
                    equipment: &[],
                    links: Some(&links),
                    passives: &passives,
                },
            );
            assert!(!result.prefers_catalog());
            let report = result.damage.unwrap();
            assert_eq!(
                report
                    .parts
                    .iter()
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>(),
                labels
            );
            for (p, expected) in report.parts.iter().zip(amounts) {
                assert_eq!([p.minimum, p.maximum], expected);
            }
            assert!(
                report
                    .parts
                    .iter()
                    .all(|p| p.dps.is_none() && p.rate.is_none())
            );
            assert!(report.parts[1].crit_chance.is_none());
            if let Some(bolts) = report.parts.get(2) {
                assert_eq!(report.parts[0].mana_per_use, Some(104.));
                assert_eq!(report.parts[0].crit_chance, Some(7.));
                assert_eq!([bolts.minimum, bolts.maximum], amounts[0]);
                assert!(bolts.note.as_deref().unwrap().contains("Fire Infusion"));
                assert!(report.parts[1..].iter().all(|p| p.mana_per_use.is_none()));
            } else {
                assert_eq!(report.parts[0].crit_chance, Some(15.));
                assert!(report.parts.iter().all(|p| p.mana_per_use.is_none()));
                assert!(
                    result
                        .catalog
                        .resources
                        .actions
                        .iter()
                        .flat_map(|a| &a.costs)
                        .any(|c| c.key == "ManaPerMinute" && c.base == 3634.)
                );
            }
        }
    }
    #[test]
    fn named_multipart_spells_match_between_snapshot_and_draft_gear_projection() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let catalog = builds::drafts::Catalog::new(&root);
        let mut snapshot = calc::planned();
        snapshot["character_class"] = json!("Sorceress");
        snapshot["ascendancy"] = json!("Stormweaver");
        snapshot["tree"] = json!([]);
        for id in [
            "Metadata/Items/Gem/SkillGemFireball",
            "Metadata/Items/Gem/SkillGemBonestorm",
            "Metadata/Items/Gems/SkillGemVolcano",
        ] {
            snapshot["gems"] = json!([{"id":id,"lv":15,"links":[]}]);
            let items =
                snapshot_skill_equipment(calc::checked_snapshot_equipment(&snapshot).unwrap());
            let detail = catalog.skill_detail(id).unwrap();
            let from_draft = calc::skill_system::evaluate_group(
                id,
                calc::skill_system::Input {
                    detail: &detail,
                    base: 15,
                    equipment: &items,
                    links: Some(&[]),
                    passives: &Default::default(),
                },
            )
            .damage
            .unwrap();
            let reports = evaluate_snapshot_groups(&snapshot, &root, Default::default());
            let from_snapshot = reports.iter().find(|r| r.group_id == id).unwrap();
            assert_eq!(from_snapshot.effective_level, from_draft.effective_level);
            assert_eq!(from_snapshot.parts.len(), from_draft.parts.len());
            for (snapshot_part, draft_part) in from_snapshot.parts.iter().zip(from_draft.parts) {
                assert_eq!(snapshot_part.name, draft_part.name);
                assert_eq!(
                    [snapshot_part.minimum, snapshot_part.maximum],
                    [draft_part.minimum, draft_part.maximum]
                );
                assert_eq!(snapshot_part.crit_chance, draft_part.crit_chance);
                assert_eq!(snapshot_part.mana_per_use, draft_part.mana_per_use);
            }
        }
    }
    #[test]
    fn volcano_keeps_two_area_hits_and_two_distinct_cost_units() {
        use calc::{
            skill_modifiers::HitModifiers,
            skill_resources::Support,
            skill_system::{Input, evaluate_group},
        };
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let catalog = builds::drafts::Catalog::new(&root);
        let id = "Metadata/Items/Gems/SkillGemVolcano";
        let detail = catalog.skill_detail(id).unwrap();
        let support = "Metadata/Items/Gems/SupportGemConcentratedEffect";
        let support_detail = catalog.support_detail(support).unwrap();
        let links = [Support {
            id: support,
            name: "Concentrated Area",
            detail: Some(&support_detail),
        }];
        let passives = HitModifiers::default();
        let evaluate = |links| {
            evaluate_group(
                id,
                Input {
                    detail: &detail,
                    base: 20,
                    equipment: &[],
                    links,
                    passives: &passives,
                },
            )
        };
        let linked = evaluate(Some(&links));
        let base = evaluate(Some(&[]));
        for (result, amounts) in [
            (base, [[129., 194.], [99., 149.]]),
            (linked, [[168., 252.], [129., 194.]]),
        ] {
            assert!(!result.prefers_catalog());
            let report = result.damage.unwrap();
            assert_eq!(report.parts.len(), 2);
            assert_eq!(report.parts[0].name, "Eruption");
            assert_eq!(report.parts[1].name, "Projectiles");
            assert!(result.catalog.parts.iter().all(|p| p.component != "Hidden"));
            for (p, bounds) in report.parts.iter().zip(amounts) {
                assert_eq!([p.minimum, p.maximum], bounds);
                assert!(p.rate.is_none() && p.dps.is_none());
            }
            assert_eq!(report.parts[0].mana_per_use, Some(73.));
            assert!(report.parts[1].mana_per_use.is_none());
            assert!(
                result
                    .catalog
                    .resources
                    .actions
                    .iter()
                    .flat_map(|a| &a.costs)
                    .any(|c| c.key == "ManaPerMinute"
                        && c.base == 3680.
                        && c.mana_with_supports.is_none())
            );
        }
    }
}
