//! Draft adapter for the shared Spirit scorer. A missing activation record,
//! ambiguous action, or unverified grant is not zero reservation.
use crate::ascendancy_grants::{Identity, VariantGrant};
use builds::drafts::{
    Catalog, Workspace,
    skill_slots::SlotState,
    spirit_plan::{Mode, Scope},
};
use calc::{
    draft_sheet::Sheet, skill_modifiers::HitModifiers, skill_resources, skill_system, spirit,
};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Debug)]
pub struct Budget {
    /// Sum of the verified active rows, not necessarily every active skill.
    pub known_reserved: Option<f64>,
    pub available: Option<f64>,
    pub lines: Vec<String>,
    pub unresolved: Vec<String>,
}

fn has_reservation_flag(detail: &Value) -> bool {
    detail["effects"]
        .as_array()
        .into_iter()
        .flatten()
        .any(skill_resources::reserves_spirit)
}

fn support_may_reserve(detail: &Value) -> bool {
    detail["effects"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|effect| {
            !effect["static"]["reservations"].is_null()
                || effect["always"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .any(|line| line.to_ascii_lowercase().contains("reserv"))
        })
}

// Identity evidence does not establish activation, rank, support links or a
// reservation amount for an ascendancy-granted action.
fn variant_reservation_note(catalog: &Catalog<'_>, grant: &VariantGrant) -> Option<String> {
    let source = format!(
        "Ascendancy passive #{}, effect #{}",
        grant.node_id, grant.effect_id
    );
    let (gem, actions) = match &grant.identity {
        Identity::Unavailable(reason) => {
            return Some(format!(
                "{source}: Spirit reservation is unverified. {reason}."
            ));
        }
        Identity::Verified { gem_id, action_ids } => (gem_id, action_ids),
    };
    let detail = catalog.skill_detail(gem);
    let exact = detail.as_ref().and_then(|d| d["effects"].as_array());
    let no_reservation = exact.is_some_and(|effects| {
        !effects.is_empty()
            && effects.iter().all(|effect| {
                effect["types"].as_array().is_some_and(|types| {
                    !types.is_empty()
                        && types.iter().all(|tag| tag.as_str().is_some())
                        && !types
                            .iter()
                            .any(|tag| tag == "ReserveInAllSets" || tag == "MultipleReservation")
                }) && !skill_resources::reserves_spirit(effect)
            })
    });
    if no_reservation {
        return None;
    }
    let label = catalog.gem_label(gem, false).unwrap_or_else(|| gem.clone());
    Some(format!(
        "{source} ({label}; {}): Spirit reservation or activation is not verified for this weapon set.",
        actions.join(", ")
    ))
}

#[derive(Default)]
pub struct GrantBudget<'a> {
    pub unknown_direct: bool,
    pub hound_roster: Option<u64>,
    pub variants: &'a [VariantGrant],
    pub class_commands: &'a [builds::drafts::granted_command::GrantedCommand],
}

pub fn draft_budget(
    draft: &Workspace,
    root: &Path,
    items: &[Value],
    passive_hits: &HitModifiers,
    sheet: &Sheet,
    grants: GrantBudget<'_>,
) -> Budget {
    let catalog = Catalog::new(root);
    let diagnostics = draft.loadout.validate(&catalog);
    let slots = draft.skill_slots(&catalog);
    let mut budget = Budget {
        known_reserved: None,
        available: None,
        lines: Vec::new(),
        unresolved: Vec::new(),
    };
    let companion_conflict = draft.companion_roster_conflict(draft.weapon_view, &catalog);
    if let Some(reason) = companion_conflict {
        budget.unresolved.push(reason.into());
    }
    let mut counted = false;
    let mut total = 0.0;
    for (i, group) in draft.loadout.groups().iter().enumerate() {
        if slots.rows[i] != SlotState::Equipped {
            continue;
        }
        let id = group.gem();
        let name = catalog.gem_label(id, false).unwrap_or_else(|| id.into());
        let Some(rule) = catalog.reservation_rule(id) else {
            if group.supports().iter().any(|support| {
                catalog
                    .support_detail(support)
                    .is_some_and(|detail| support_may_reserve(&detail))
            }) {
                budget.unresolved.push(format!(
                    "{name}: linked reservation has no verified reservation action."
                ));
            }
            continue;
        };
        let count = match draft.checked_reservation_count(draft.weapon_view, id, rule.scope) {
            Ok(Some(count)) => count,
            Ok(None) => {
                let scope = if rule.scope == Scope::BothSets {
                    "both weapon sets"
                } else {
                    "this weapon set"
                };
                budget
                    .unresolved
                    .push(format!("{name}: activation not recorded for {scope}."));
                continue;
            }
            Err(reason) => {
                budget.unresolved.push(format!("{name}: {reason}"));
                continue;
            }
        };
        if count == 0 {
            budget.lines.push(format!("{name}: recorded inactive."));
            counted = true;
            continue;
        }
        match catalog.companion_capacity(id) {
            Ok(Some(cap)) if companion_conflict.is_none() => {
                budget.lines.push(format!(
                    "{name}: one Companion capacity unit ({}).",
                    if cap.pack {
                        "pack, not a member count"
                    } else {
                        "single companion"
                    }
                ));
            }
            Ok(Some(_)) => continue,
            Err(reason) => {
                budget.unresolved.push(format!("{name}: {reason}"));
                continue;
            }
            Ok(None) => {}
        }
        let result = active_cost(ActiveInput {
            draft,
            catalog: &catalog,
            group,
            mode: rule.mode,
            items,
            passives: passive_hits,
            sheet,
            links_verified: diagnostics
                .as_ref()
                .is_ok_and(|rows| !rows.iter().any(|row| row.group == i)),
        });
        match result {
            Ok((base, linked_base, each)) => {
                let spent = each * f64::from(count);
                let base_description = linked_base.map_or_else(
                    || format!("{base:.0} base each"),
                    |linked| format!("{base:.0} base → {linked:.4} with links, before efficiency"),
                );
                budget.lines.push(format!(
                    "{name}: {count} × {each:.0} Spirit ({base_description}) = {spent:.0}."
                ));
                total += spent;
                counted = true;
            }
            Err(reason) => budget.unresolved.push(format!("{name}: {reason}")),
        }
    }

    // A grant can be equipped without occupying a main gem slot. Never
    // silently count it as inactive just because there is no gem UI row.
    for item in items {
        let name = item["name"].as_str().unwrap_or("Equipped item");
        for grant in item["unresolved_item_grants"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            budget.unresolved.push(format!(
                "{name}: item skill grant identity unresolved: {grant}."
            ));
        }
        for id in item["granted_skill_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if id == "Metadata/Items/Gem/SkillGemHeartOfIce"
                && item["id"] == "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8"
            {
                // Reviewed zero-cost item grant for the exact planned sceptre.
                continue;
            }
            if catalog
                .skill_detail(id)
                .is_none_or(|detail| has_reservation_flag(&detail))
            {
                budget.unresolved.push(format!(
                    "{name}: reservation of item grant {id} is not verified."
                ));
            }
        }
        if item["rarity"] == "Unique"
            && item["lines"].as_array().is_some_and(|lines| {
                lines
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|line| line.to_ascii_lowercase().contains("grants skill"))
            })
        {
            budget.unresolved.push(format!(
                "{name}: unique skill grant is not modeled in this Spirit plan."
            ));
        }
    }
    if let Some(count) = grants.hound_roster {
        let id = crate::ascendancy_grants::HOUND_GEM;
        let found = draft.hound_group_index();
        let unambiguous = found.is_some()
            || !draft
                .loadout
                .groups()
                .iter()
                .any(|g| builds::drafts::hound_grant::is_hound(g.gem()));
        let verified = unambiguous
            && found.is_none_or(|i| {
                diagnostics
                    .as_ref()
                    .is_ok_and(|rows| !rows.iter().any(|row| row.group == i))
            });
        let ids = found.map_or(&[][..], |i| draft.loadout.groups()[i].supports());
        let exact = ids
            .iter()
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
            .map(|(id, name, detail)| skill_resources::Support {
                id,
                name,
                detail: detail.as_ref(),
            })
            .collect::<Vec<_>>();
        if verified && skill_resources::free_grant_links_are_free(&links) {
            budget.lines.push(format!("Summon Infernal Hound: granted roster {count} · 0 base Spirit reservation (checked links)."));
            counted = true;
        } else {
            budget
                .unresolved
                .push("Infernal Hound: linked Spirit reservation is not verified.".into());
        }
        if draft
            .reservation_count(draft.weapon_view, id)
            .is_some_and(|n| u64::from(n) > count)
        {
            budget
                .unresolved
                .push("Infernal Hound: saved count exceeds current granted capacity.".into());
        }
    }
    for grant in grants.class_commands {
        let name = catalog
            .gem_label(grant.gem(), false)
            .unwrap_or_else(|| grant.gem().into());
        let Some(index) = grant.group_index(draft).ok() else {
            budget
                .unresolved
                .push(format!("{name}: duplicate saved grant link groups."));
            continue;
        };
        let verified = index.is_none_or(|i| {
            diagnostics
                .as_ref()
                .is_ok_and(|rows| !rows.iter().any(|r| r.group == i))
        });
        let ids = index.map_or(&[][..], |i| draft.loadout.groups()[i].supports());
        let exact = ids
            .iter()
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
            .map(|(id, name, detail)| skill_resources::Support {
                id,
                name,
                detail: detail.as_ref(),
            })
            .collect::<Vec<_>>();
        if verified
            && grant.free_base_reservation(&catalog)
            && skill_resources::free_grant_links_are_free(&links)
        {
            budget.lines.push(format!(
                "{name}: 0 Spirit reservation (exact allocated grant and checked links)."
            ));
            counted = true;
        } else {
            budget.unresolved.push(format!("{name}: base or linked Spirit reservation is not verified for this allocated grant."));
        }
    }
    if grants.unknown_direct {
        budget.unresolved.push(
            "An allocated passive grants a skill that is not modeled in this Spirit plan.".into(),
        );
    }
    budget.unresolved.extend(
        grants
            .variants
            .iter()
            .filter_map(|grant| variant_reservation_note(&catalog, grant)),
    );
    let complete = budget.unresolved.is_empty();
    budget.known_reserved = (complete || counted).then_some(total);
    budget.available = spirit::remaining(sheet.spirit_pool, total, complete);
    if sheet.spirit_pool.is_none() {
        budget.unresolved.push(
            "The full Spirit pool is not verified from the recorded gear and passives.".into(),
        );
    }
    budget
}

struct ActiveInput<'a> {
    draft: &'a Workspace,
    catalog: &'a Catalog<'a>,
    group: &'a loadout::SkillGroup,
    mode: Mode,
    items: &'a [Value],
    passives: &'a HitModifiers,
    sheet: &'a Sheet,
    links_verified: bool,
}

fn active_cost(input: ActiveInput<'_>) -> Result<(f64, Option<f64>, f64), &'static str> {
    let ActiveInput {
        draft,
        catalog,
        group,
        mode,
        items,
        passives,
        sheet,
        links_verified,
    } = input;
    if mode == Mode::Ambiguous || !links_verified {
        return Err("The reservation action or linked supports are not verified.");
    }
    if !sheet.spirit_efficiency_verified {
        return Err("An applicable reservation efficiency is not verified.");
    }
    let base_level = group.level().ok_or("Record the base gem level.")?;
    if catalog
        .planned_gem_minimum(group.gem())
        .is_some_and(|min| base_level < min)
    {
        return Err("The recorded level is below this gem's verified minimum.");
    }

    let exact = group
        .supports()
        .iter()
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
        .map(|(id, name, detail)| skill_resources::Support {
            id,
            name,
            detail: detail.as_ref(),
        })
        .collect::<Vec<_>>();

    let (resources, minion, undead) = if group.gem() == builds::drafts::BIND_SPECTRE {
        let (name, spirit) = draft
            .bound_spectre_reservation()
            .ok_or("No exact Spectre is bound.")?;
        let bound = draft.bound_spectre().ok_or("No exact Spectre is bound.")?;
        if sheet.spirit_efficiency.has_undead() {
            return Err("Undead reservation eligibility is not verified for this bound Spectre.");
        }
        let detail = json!({"effects":[{"id":bound,"name":name,
            "types":["MultipleReservation"],"static":{"reservations":{"spirit":spirit}}}]});
        (
            skill_resources::evaluate(&detail, Some(u64::from(base_level)), Some(&links)),
            true,
            false,
        )
    } else {
        let detail = catalog
            .skill_detail(group.gem())
            .ok_or("No pinned skill record.")?;
        let checked = skill_system::evaluate(skill_system::Input {
            detail: &detail,
            base: u64::from(base_level),
            equipment: skill_system::GearContext::from_selected_set(
                skill_system::ActiveWeaponSet::try_from(draft.weapon_view)?,
                items,
            ),
            links: Some(&links),
            passives,
        });
        let effects = detail["effects"]
            .as_array()
            .ok_or("No pinned reservation effect.")?;
        let effect = effects
            .iter()
            .find(|row| skill_resources::reserves_spirit(row))
            .ok_or("No pinned reservation effect.")?;
        let types = effect["types"]
            .as_array()
            .ok_or("The reservation actor is not verified.")?;
        let expected = effect["id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or("The reservation action ID is missing.")?;
        if checked
            .resources
            .actions
            .iter()
            .filter(|row| row.spirit.is_some())
            .any(|row| row.id != expected)
        {
            return Err("The reservation cannot be assigned to one exact action.");
        }
        (
            checked.resources,
            types.iter().any(|k| k == "Minion"),
            types.iter().any(|k| k == "CreatesUndeadMinion"),
        )
    };
    if !resources.unavailable_reservation.is_empty() {
        return Err("One or more linked reservation effects are not modeled.");
    }
    let mut actions = resources.actions.iter().filter(|a| a.spirit.is_some());
    let action = actions
        .next()
        .ok_or("No checked reservation at the selected effective level.")?;
    if actions.next().is_some() || action.per_entity != (mode == Mode::PerEntity) {
        return Err("The exact action or copy scope is ambiguous.");
    }
    let base = action.spirit.ok_or("Missing base reservation.")?;
    let each = spirit::reserved_each(
        action.spirit_with_supports.unwrap_or(base),
        sheet.spirit_efficiency.applied(minion, undead),
    )
    .ok_or("Invalid reservation amount.")?;
    Ok((base, action.spirit_with_supports, each))
}

#[cfg(test)]
mod tests {
    use super::*;
    use calc::draft_sheet::{self, Input};
    use loadout::Slot;

    const WIND: &str = "Metadata/Items/Gem/SkillGemWindDancer";
    const SCEPTRE: &str = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8";
    const HARVESTER: &str = "Metadata/Monsters/PlagueBringer/PlagueBringer";

    fn read(w: &Workspace, root: &Path) -> Budget {
        let gear = w.calculation_items(root);
        let sheet = draft_sheet::evaluate(Input {
            class: [7, 15, 7],
            level: Some(60),
            chosen: [0; 3],
            unassigned: 0,
            ordinary: &[],
            campaign: Default::default(),
            mana_from_one_sixth_of_life: false,
            gear: calc::skill_system::GearContext::from_recorded(&gear),
        })
        .unwrap();
        draft_budget(
            w,
            root,
            &gear,
            &HitModifiers::default(),
            &sheet,
            GrantBudget::default(),
        )
    }

    #[test]
    fn exact_blink_uses_both_sets_without_rewriting_legacy_conflict() {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/poe2-1.0.0.4-native-seed-v1");
        let catalog = Catalog::new(&root);
        let id = "Metadata/Items/Gem/SkillGemBlink";
        let detail = catalog.skill_detail(id).unwrap();
        let action = detail["effects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "BlinkReservationPlayer")
            .unwrap();
        assert_eq!(action["static"]["reservations"]["spirit"], 60);
        assert!(
            action["types"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "ReserveInAllSets")
        );
        assert!(
            action["always"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "Must be active in both Weapon Sets")
        );
        assert_eq!(catalog.reservation_rule(id).unwrap().scope, Scope::BothSets);
        for supported in [
            "Metadata/Items/Gem/SkillGemConvalescence",
            "Metadata/Items/Gem/SkillGemSacrifice",
            "Metadata/Items/Gems/SkillGemEternalRage",
        ] {
            assert_eq!(
                catalog.reservation_rule(supported).unwrap().scope,
                Scope::BothSets
            );
        }
        assert_eq!(catalog.reservation_rule(WIND).unwrap().scope, Scope::PerSet);
        let mut w = Workspace::default();
        w.equip_base(Slot::MainHand, Some(SCEPTRE), &catalog)
            .unwrap();
        w.place_skill(0, id, &catalog).unwrap();
        w.record_reservation(1, id, Some(1), &catalog).unwrap();
        let mut recorded = w.to_json();
        assert_eq!(
            recorded["spirit_plan"],
            json!([{"set":1,"gem":id,"count":1},{"set":2,"gem":id,"count":1}])
        );
        let mut w = Workspace::from_json(&recorded, &root).unwrap();
        assert_eq!(read(&w, &root).known_reserved, Some(60.));
        w.weapon_view = 2;
        assert_eq!(read(&w, &root).known_reserved, Some(60.));
        assert_eq!(read(&w, &root).available, Some(-60.));

        for rows in [
            json!([{"set":1,"gem":id,"count":1},{"set":2,"gem":id,"count":0}]),
            json!([{"set":1,"gem":id,"count":1}]),
        ] {
            recorded["spirit_plan"] = rows;
            let mut legacy = Workspace::from_json(&recorded, &root).unwrap();
            assert_eq!(legacy.to_json(), recorded);
            for set in [1, 2] {
                legacy.weapon_view = set;
                let b = read(&legacy, &root);
                assert_eq!((b.known_reserved, b.available), (None, None));
                assert!(
                    b.unresolved
                        .iter()
                        .any(|r| r.contains("Both weapon sets must match"))
                );
            }
            legacy.weapon_view = 1;
            assert_eq!(legacy.to_json(), recorded);
            legacy.record_reservation(2, id, Some(0), &catalog).unwrap();
            assert_eq!(legacy.reservation_count(1, id), Some(0));
            assert_eq!(legacy.reservation_count(2, id), Some(0));
            assert_eq!(read(&legacy, &root).known_reserved, Some(0.));
            legacy.record_reservation(2, id, None, &catalog).unwrap();
            assert_eq!(legacy.reservation_count(1, id), None);
            assert_eq!(legacy.reservation_count(2, id), None);
        }
    }

    #[test]
    fn exact_spirit_after_restart_keeps_activation_and_weapon_sets_separate() {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/poe2-1.0.0.4-native-seed-v1");
        let catalog = Catalog::new(&root);
        let mut w = Workspace::default();
        w.equip_base(Slot::MainHand, Some(SCEPTRE), &catalog)
            .unwrap();
        w.place_skill(0, WIND, &catalog).unwrap();
        let unknown = read(&w, &root);
        assert!(unknown.known_reserved.is_none() && unknown.available.is_none());
        assert_eq!(w.to_json()["schema"], 1);

        w.record_reservation(1, WIND, Some(1), &catalog).unwrap();
        w.record_reservation(2, WIND, Some(0), &catalog).unwrap();
        assert_eq!(w.to_json()["schema"], 7);
        let mut invalid = w.to_json();
        let duplicate = invalid["spirit_plan"][0].clone();
        invalid["spirit_plan"]
            .as_array_mut()
            .unwrap()
            .push(duplicate);
        assert!(Workspace::from_json(&invalid, &root).is_err());
        let mut invalid = w.to_json();
        invalid["spirit_plan"][0]["count"] = json!(2);
        assert!(Workspace::from_json(&invalid, &root).is_err());
        let mut w = Workspace::from_json(&w.to_json(), &root).unwrap();
        let active = read(&w, &root);
        assert_eq!(
            (active.known_reserved, active.available),
            (Some(30.), Some(70.))
        );
        w.weapon_view = 2;
        let off = read(&w, &root);
        assert_eq!((off.known_reserved, off.available), (Some(0.), Some(0.)));
        w.record_reservation(2, WIND, Some(1), &catalog).unwrap();
        assert_eq!(read(&w, &root).available, Some(-30.));
        assert!(w.record_reservation(2, WIND, Some(2), &catalog).is_err());
        w.remove_skill(0, &catalog).unwrap();
        assert_eq!(w.reservation_count(1, WIND), None);
        assert_eq!(w.reservation_count(2, WIND), None);
    }

    #[test]
    fn selected_current_unique_roll_controls_only_undead_reservation_after_reopen() {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/poe2-1.0.0.4-native-seed-v1");
        let catalog = Catalog::new(&root);
        let mut w = Workspace::default();
        const BRUTE: &str = "Metadata/Items/Gems/SkillGemSkeletalBrute";
        const FIELD: &str = "mod:UniqueUndeadMinionReservation1";
        w.equip_base(Slot::MainHand, Some(SCEPTRE), &catalog)
            .unwrap();
        w.equip_base(Slot::Boots, Some("unique:110"), &catalog)
            .unwrap();
        w.place_skill(0, BRUTE, &catalog).unwrap();
        w.set_planned_gem_level(0, Some(20), &catalog).unwrap();
        w.record_reservation(1, BRUTE, Some(2), &catalog).unwrap();
        w.record_reservation(2, BRUTE, Some(0), &catalog).unwrap();
        w.place_skill(1, WIND, &catalog).unwrap();
        w.record_reservation(1, WIND, Some(1), &catalog).unwrap();
        w.record_reservation(2, WIND, Some(0), &catalog).unwrap();
        let unknown = read(&w, &root);
        assert!(unknown.available.is_none());
        assert!(
            unknown
                .unresolved
                .iter()
                .any(|line| line.contains("reservation efficiency"))
        );
        for (exact, expected) in [(20, 110.), (23, 108.), (30, 104.)] {
            w.set_unique_roll(Slot::Boots, 3, FIELD, Some(exact), &catalog)
                .unwrap();
            let reopened = Workspace::from_json(&w.to_json(), &root).unwrap();
            let budget = read(&reopened, &root);
            assert_eq!(
                budget.known_reserved,
                Some(expected),
                "{exact}: {:?}",
                budget.unresolved
            );
            assert_eq!(
                budget.available,
                Some(100. - expected),
                "{exact}: {:?}",
                budget.unresolved
            );
            assert!(
                budget
                    .lines
                    .iter()
                    .any(|row| row.contains("Wind Dancer: 1 × 30 Spirit"))
            );
        }
        w.set_unique_roll(Slot::Boots, 3, FIELD, None, &catalog)
            .unwrap();
        assert!(read(&w, &root).available.is_none());
    }

    #[test]
    fn bound_spectre_and_recorded_count_are_both_required_for_reservation() {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/poe2-1.0.0.4-native-seed-v1");
        let catalog = Catalog::new(&root);
        let mut w = Workspace::default();
        let id = builds::drafts::BIND_SPECTRE;
        w.place_skill(0, id, &catalog).unwrap();
        assert!(w.record_reservation(1, id, Some(2), &catalog).is_err());
        w.set_bound_spectre(Some(HARVESTER)).unwrap();
        assert_eq!(read(&w, &root).available, None);
        w.record_reservation(1, id, Some(2), &catalog).unwrap();
        let w = Workspace::from_json(&w.to_json(), &root).unwrap();
        let base = f64::from(w.bound_spectre_reservation().unwrap().1);
        assert!(base > 0.0);
        let active = read(&w, &root);
        assert_eq!(
            (active.known_reserved, active.available),
            (Some(2.0 * base), Some(-2.0 * base))
        );
        let mut w = w;
        w.set_bound_spectre(None).unwrap();
        assert_eq!(w.reservation_count(1, id), None);
        assert_eq!(read(&w, &root).available, None);
    }
    #[test]
    fn saved_brute_support_reservations_compose_and_do_not_spend_inactive_set() {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/poe2-1.0.0.4-native-seed-v1");
        let catalog = Catalog::new(&root);
        let mut w = Workspace::default();
        const BRUTE: &str = "Metadata/Items/Gems/SkillGemSkeletalBrute";
        const ESSENCE: &str = "Metadata/Items/Gems/SupportGemEssenceHarvest";
        const HULKING: &str = "Metadata/Items/Gem/SupportGemEnormity";
        w.equip_base(Slot::MainHand, Some(SCEPTRE), &catalog)
            .unwrap();
        w.place_skill(0, BRUTE, &catalog).unwrap();
        w.set_planned_gem_level(0, Some(20), &catalog).unwrap();
        w.record_reservation(1, BRUTE, Some(2), &catalog).unwrap();
        w.record_reservation(2, BRUTE, Some(0), &catalog).unwrap();
        assert_eq!(read(&w, &root).known_reserved, Some(96.));
        w.loadout = w.loadout.add_support(0, ESSENCE, &catalog).unwrap();
        assert_eq!(read(&w, &root).known_reserved, Some(106.));
        w.loadout = w.loadout.add_support(0, HULKING, &catalog).unwrap();
        let mut reopened = Workspace::from_json(&w.to_json(), &root).unwrap();
        let out = read(&reopened, &root);
        assert_eq!(
            (out.known_reserved, out.available),
            (Some(138.), Some(-38.))
        );
        assert!(
            out.lines
                .iter()
                .any(|line| line.contains("48 base → 68.6400 with links"))
        );
        reopened.weapon_view = 2;
        assert_eq!(read(&reopened, &root).known_reserved, Some(0.));
        reopened.weapon_view = 1;
        reopened.loadout = reopened
            .loadout
            .remove_support(0, ESSENCE, &catalog)
            .unwrap();
        assert_eq!(read(&reopened, &root).known_reserved, Some(124.));
        // The native helmet's minion-only efficiency is applied after the
        // verified link multiplier, with exactly one rounding per minion.
        const HELMET: &str = "Metadata/Items/Armours/Helmets/FourHelmetInt8Endgame";
        reopened.level = Some(50);
        reopened
            .equip_base(Slot::Helmet, Some(HELMET), &catalog)
            .unwrap();
        let mut exact_saved = reopened.to_json();
        exact_saved["item_sockets"] = serde_json::json!([{
            "slot": "helmet", "set": 0, "item": HELMET,
            "sockets": [{"state":"filled", "id":"Metadata/Items/SoulCores/TalismanSpecial7"}]
        }]);
        reopened = Workspace::from_json(&exact_saved, &root).unwrap();
        assert_eq!(read(&reopened, &root).known_reserved, Some(116.));
        reopened.loadout = reopened.loadout.add_support(0, ESSENCE, &catalog).unwrap();
        assert_eq!(read(&reopened, &root).known_reserved, Some(128.));
    }
}
