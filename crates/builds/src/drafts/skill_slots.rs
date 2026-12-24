//! Equipped top-level skill gem limits. This does not count support links,
//! nested skills, hotbar bindings, or skills granted by items/ascendancy.
use super::{Catalog, Workspace};
use loadout::Slot;
use std::collections::BTreeSet;

pub const BASE_SKILL_SLOTS: usize = 9;
pub const UNSET_RING: &str = "Metadata/Items/Rings/FourRing11";
const BURSTING_DECAY: &str = "unique:362";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SlotState {
    Equipped,
    Overflow,
    Duplicate,
    GrantedSkill,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkillSlots {
    pub capacity: usize,
    pub used: usize,
    pub rows: Vec<SlotState>,
}

/// Acquisition evidence, not a damage-table coverage check. Gem cut level
/// need not have an exported stat curve (e.g. Raging Spirits).
pub(super) fn cutting_tier(detail: &serde_json::Value) -> Option<u8> {
    let tier = u8::try_from(detail["tier"].as_u64()?).ok()?;
    ((1..=20).contains(&tier)
        && detail["cutting"]
            .as_array()?
            .iter()
            .any(|name| name.as_str().is_some_and(|s| !s.trim().is_empty())))
    .then_some(tier)
}

impl Catalog<'_> {
    /// Start a new planned gem at its pinned cutting tier, never the character's
    /// level or a nearby row of the game-data stat table.
    pub fn planned_gem_minimum(&self, id: &str) -> Option<u8> {
        self.socketable_skill(id)?;
        cutting_tier(&self.skill_detail(id)?)
    }
}

impl Workspace {
    pub fn skill_slots(&self, catalog: &Catalog<'_>) -> SkillSlots {
        // Both IDs have a verified +1 implicit. Ordinary workbench rolls
        // change explicit affixes only. Do not assume other unique/corrupted
        // Unset bases retain this implicit or double-count their base.
        let ring_slots = [Slot::RingLeft, Slot::RingRight]
            .into_iter()
            .filter(|&s| matches!(self.loadout.equipped(s), Some(UNSET_RING | BURSTING_DECAY)))
            .count();
        let capacity = BASE_SKILL_SLOTS + ring_slots;
        let mut used = 0;
        let mut seen = BTreeSet::new();
        let rows = self
            .loadout
            .groups()
            .iter()
            .map(|g| {
                if catalog.socketable_skill(g.gem()).is_none() {
                    SlotState::GrantedSkill
                } else if !seen.insert(g.gem()) {
                    SlotState::Duplicate
                } else if used == capacity {
                    SlotState::Overflow
                } else {
                    used += 1;
                    SlotState::Equipped
                }
            })
            .collect();
        SkillSlots {
            capacity,
            used,
            rows,
        }
    }

    /// Enforce current placement rules for edits, not for loading old saves.
    /// Unequipping a slot-granting ring retains every saved row and its links.
    pub fn place_skill(
        &mut self,
        index: usize,
        id: &str,
        catalog: &Catalog<'_>,
    ) -> crate::Result<()> {
        let groups = self.loadout.groups();
        if groups.get(index).is_some_and(|g| {
            super::hound_grant::is_hound(g.gem())
                || super::granted_command::is_grant(g.gem(), catalog)
        }) {
            return Err("Use the allocated class-grant editor.".into());
        }
        if groups.get(index).is_some_and(|g| g.gem() == id) {
            return Ok(());
        }
        let Some(gem) = catalog.socketable_skill(id) else {
            return Err("This skill cannot be placed in a main skill gem slot.".into());
        };
        if groups
            .iter()
            .enumerate()
            .any(|(i, g)| i != index && g.gem() == gem.id)
        {
            return Err("This skill gem already occupies a main skill slot.".into());
        }
        let slots = self.skill_slots(catalog);
        let already_uses_slot = groups.get(index).is_some_and(|prior| {
            catalog.socketable_skill(prior.gem()).is_some()
                && groups
                    .iter()
                    .enumerate()
                    .all(|(i, other)| i == index || other.gem() != prior.gem())
        });
        if !already_uses_slot && slots.used >= slots.capacity {
            return Err(format!(
                "All {} skill gem slots are in use. Remove a group or equip a slot-granting ring.",
                slots.capacity
            )
            .into());
        }
        let next = self.loadout.set_skill_group(index, &gem.id, catalog)?;
        self.loadout = next.set_gem_level(index, catalog.planned_gem_minimum(&gem.id), catalog)?;
        self.clear_orphan_spectre();
        self.clear_orphan_reservations();
        Ok(())
    }

    /// Check new level edits without rewriting any pre-existing save.
    pub fn set_planned_gem_level(
        &mut self,
        index: usize,
        level: Option<u8>,
        catalog: &Catalog<'_>,
    ) -> crate::Result<()> {
        let group = self
            .loadout
            .groups()
            .get(index)
            .ok_or("Select a gem first.")?;
        if super::hound_grant::is_hound(group.gem())
            || super::granted_command::is_grant(group.gem(), catalog)
        {
            return Err("Grant rank comes from character level.".into());
        }
        if let (Some(level), Some(min)) = (level, catalog.planned_gem_minimum(group.gem()))
            && level < min
        {
            return Err(format!("This gem's minimum base level is {min}.").into());
        }
        self.loadout = self.loadout.set_gem_level(index, level, catalog)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use loadout::Draft;
    const ITEM_TRIGGERED_SPARK: &str = "Metadata/Items/Gem/SkillGemUniqueEarthboundTriggeredSpark";

    #[test]
    fn new_gems_record_the_pinned_cutting_level() {
        let root = catalog::default_release();
        let c = Catalog::new(&root);
        let mut w = Workspace::default();
        for (index, id, expected) in [
            (0, "Metadata/Items/Gem/SkillGemEntangle", 1),
            (1, "Metadata/Items/Gems/SkillGemBladePlunge", 5),
        ] {
            w.place_skill(index, id, &c).unwrap();
            assert_eq!(w.loadout.groups()[index].level(), Some(expected), "{id}");
        }
    }

    #[test]
    fn exact_cutting_evidence_partitions_every_pinned_skill() {
        let path = catalog::default_release();
        let c = Catalog::new(&path);
        let all = catalog::search_gems(&path, catalog::Module::Skills, "").unwrap();
        assert_eq!(all.len(), 644);
        let eligible = all
            .iter()
            .filter_map(|row| c.planned_gem_minimum(&row.id).map(|min| (row, min)))
            .collect::<Vec<_>>();
        assert_eq!(eligible.len(), 291);
        for row in &all {
            assert_eq!(
                c.planned_gem_minimum(&row.id),
                crate::gem_picker::planned_minimum(&row.id),
                "{}",
                row.id
            );
        }
        let count = |name| eligible.iter().filter(|(row, _)| row.name == name).count();
        assert_eq!(count("Ember Fusillade"), 1);
        assert_eq!(count("Herald of Ash"), 1);
        assert_eq!(count("Parry"), 0);
        assert_eq!(count("Mana Drain"), 0);
        assert_eq!(count("Called Shots"), 0);
        assert_eq!(count("Cast on Freeze"), 0);
        assert_eq!(count("Cast on Elemental Ailment"), 1);
        assert_eq!(count("Projected Mirage"), 1);
        for (gem, tier) in [
            ("Raging Spirits", 4),
            ("Herald of Ice", 4),
            ("Rhoa Mount", 14),
            ("Savage Fury", 4),
        ] {
            let (row, minimum) = eligible.iter().find(|(row, _)| row.name == gem).unwrap();
            assert_eq!(*minimum, tier, "{gem}");
            let mut work = Workspace::default();
            work.place_skill(0, &row.id, &c).unwrap();
            assert_eq!(work.loadout.groups()[0].level(), Some(tier));
            assert!(work.set_planned_gem_level(0, Some(tier - 1), &c).is_err());
        }
    }

    #[test]
    fn verified_minion_effect_context_enables_support_in_new_draft() {
        use loadout::{Compatibility, Resolver};
        let path = catalog::default_release();
        let c = Catalog::new(&path);
        let frost = catalog::search_gems(&path, catalog::Module::Skills, "Skeletal Frost Mage")
            .unwrap()
            .into_iter()
            .find(|g| g.name == "Skeletal Frost Mage" && c.socketable_skill(&g.id).is_some())
            .unwrap()
            .id;
        let pierce = catalog::search_gems(&path, catalog::Module::Supports, "Pierce II")
            .unwrap()
            .into_iter()
            .find(|g| g.name == "Pierce II")
            .unwrap()
            .id;
        let casting = "Metadata/Items/Gem/SupportGemConsideredCasting";
        let skill = c.gem(&frost).unwrap();
        let support = c.gem(&pierce).unwrap();
        assert_ne!(c.compatibility(&skill, &support), Compatibility::Verified);
        assert_eq!(
            c.compatibility_with_links(&skill, &support, &[]),
            Compatibility::Verified
        );
        let mut work = Workspace::default();
        work.place_skill(0, &frost, &c).unwrap();
        work.loadout = work.loadout.add_support(0, &pierce, &c).unwrap();
        assert!(work.loadout.add_support(0, casting, &c).is_err());
        assert_eq!(Workspace::from_json(&work.to_json(), &path).unwrap(), work);
    }

    #[test]
    fn native_skill_engine_checks_every_selectable_catalog_row() {
        #[derive(Default)]
        struct ActionEvidence {
            activity: &'static str,
            exact: Vec<u64>,
            resource: Vec<u64>,
            intrinsic_numeric_text: Vec<u64>,
        }

        let path = catalog::default_release();
        let data = Catalog::new(&path);
        let all = catalog::search_gems(&path, catalog::Module::Skills, "").unwrap();
        let weapon: serde_json::Value =
            serde_json::from_str(include_str!("../../../calc/src/weapon-attack-data.json"))
                .unwrap();
        let proxy: serde_json::Value =
            serde_json::from_str(include_str!("../../../calc/src/proxy-hit-data.json")).unwrap();
        let mut proxy_rows = 0;
        let mut scoped_trigger_only = 0;
        let mut command_rank_rows = 0;
        let mut herald_scenario_pairs = 0;
        let mut herald_intrinsic_to_scenario = 0;
        let mut totals = [0; 6];
        let mut projection_classes = [0u32; 4];
        let mut evaluated = 0u32;
        let mut exact_timing_rows = 0usize;
        let mut action_rank_rows = 0usize;
        let mut ranked_action_rows = 0usize;
        let passives = calc::skill_modifiers::HitModifiers::default();
        for row in all {
            let Some(min) = data.planned_gem_minimum(&row.id) else {
                continue;
            };
            totals[0] += 1;
            let detail = data.skill_detail(&row.id).unwrap();
            let mut intrinsic = false;
            let mut resources = false;
            let mut evidence = false;
            let mut by_rank: [Vec<u64>; 4] = Default::default();
            let mut timing = std::collections::BTreeSet::new();
            let mut observed_trigger_ranks = Vec::new();
            let mut herald_scenario_ranks = Vec::new();
            let mut command_actions = std::collections::BTreeMap::<_, Vec<u64>>::new();
            let mut action_coverage = std::collections::BTreeMap::<String, ActionEvidence>::new();
            for base in u64::from(min)..=20 {
                use calc::skill_system::Coverage;
                let group = calc::skill_system::evaluate_group(
                    &row.id,
                    calc::skill_system::Input {
                        detail: &detail,
                        base,
                        equipment: calc::skill_system::GearContext::from_recorded(&[]),
                        links: Some(&[]),
                        passives: &passives,
                    },
                );
                let class = match group.coverage() {
                    Coverage::ScopedCalculation => 0,
                    Coverage::IntrinsicEvidence => 1,
                    Coverage::ResourceEvidence => 2,
                    Coverage::RecordedEffects => 3,
                };
                projection_classes[class] += 1;
                by_rank[class].push(base);
                for action in &group.catalog.action_timing {
                    assert!(!action.action_id.is_empty() && !action.name.is_empty());
                    assert!(
                        action.listed_action_ms.or(action.cooldown_ms).is_some()
                            || action.stored_uses.is_some()
                    );
                    timing.insert(action.action_id.as_str().to_owned());
                    exact_timing_rows += 1;
                }
                evaluated += 1;
                if let Ok(ref damage) = group.damage {
                    for p in &damage.parts {
                        assert!(
                            p.minimum.is_finite()
                                && p.maximum.is_finite()
                                && p.maximum >= p.minimum,
                            "{}@{base}",
                            row.id
                        );
                        assert_eq!(p.dps.is_some(), p.dps_kind.is_some(), "{}@{base}", row.id);
                        assert_eq!(p.rate.is_some(), p.rate_kind.is_some(), "{}@{base}", row.id);
                    }
                }
                intrinsic |= !group.catalog.parts.is_empty();
                resources |= !group.catalog.resources.actions.is_empty();
                use calc::secondary_trigger::{TriggerObservation, observed_hit};
                if let Some(triggered) = observed_hit(
                    &row.id,
                    &detail,
                    base,
                    TriggerObservation::SuccessfulFullyImbuedParry,
                ) {
                    assert!(
                        observed_hit(&row.id, &detail, base, TriggerObservation::NotObserved)
                            .is_none()
                    );
                    assert!(triggered.parts.iter().all(|part| part.dps.is_none()));
                    observed_trigger_ranks.push(base);
                }
                if let Some(command) = calc::minion_commands::base_impact(&row.id, &detail, base) {
                    assert_eq!(command.hit.actor, calc::damage::Actor::Minion);
                    assert_ne!(command.command_id, command.action_id);
                    assert!(!command.minion_id.is_empty() && command.command_base_mana > 0.);
                    assert!(command.hit.parts.iter().all(|part| {
                        part.dps.is_none()
                            && part.rate.is_none()
                            && part.kind == calc::damage::Basis::BaseReference
                    }));
                    command_actions
                        .entry((command.command_id, command.minion_id, command.action_id))
                        .or_default()
                        .push(base);
                    command_rank_rows += 1;
                }
                if calc::heralds::supported(&row.id) {
                    assert!(calc::heralds::record(&row.id, &detail, base).is_some());
                    assert!(group.catalog.parts.is_empty(), "{}@{base}", row.id);
                    herald_scenario_ranks.push(base);
                    herald_scenario_pairs += 1;
                }
                let exact = calc::catalog_skill::evaluate(&detail, base).unwrap();
                let mut seen_actions = BTreeSet::new();
                for action in exact.actions {
                    assert!(
                        seen_actions.insert(action.id.clone()),
                        "duplicate action {} in {}@{base}",
                        action.id,
                        row.id
                    );
                    evidence |= action.has_exact_level || !action.always.is_empty();
                    action_rank_rows += 1;
                    let entry =
                        action_coverage
                            .entry(action.id)
                            .or_insert_with(|| ActionEvidence {
                                activity: action.activity.label(),
                                ..Default::default()
                            });
                    if action.has_exact_level {
                        ranked_action_rows += 1;
                        entry.exact.push(base);
                    }
                    if !action.costs.is_empty() || !action.reservations.is_empty() {
                        entry.resource.push(base);
                    }
                    if action
                        .components
                        .iter()
                        .any(|component| !component.damage.is_empty())
                    {
                        entry.intrinsic_numeric_text.push(base);
                    }
                }
            }
            let attack = weapon["rows"][&row.id].is_object();
            let proxy_hit = proxy["rows"][&row.id].is_object();
            proxy_rows += usize::from(proxy_hit);
            scoped_trigger_only += usize::from(!intrinsic && !observed_trigger_ranks.is_empty());
            if !herald_scenario_ranks.is_empty()
                && action_coverage
                    .values()
                    .any(|action| !action.intrinsic_numeric_text.is_empty())
            {
                assert_eq!(row.id, "Metadata/Items/Gem/SkillGemHeraldOfBlood");
                assert!(!intrinsic);
                herald_intrinsic_to_scenario += 1;
            }
            let actions = action_coverage
                .into_iter()
                .map(|(id, action)| {
                    serde_json::json!({
                        "id": id, "activity": action.activity,
                        "exactSourceRanks": action.exact, "resourceSourceRanks": action.resource,
                        "intrinsicNumericTextRanks": action.intrinsic_numeric_text,
                    })
                })
                .collect::<Vec<_>>();
            let commands = command_actions
                .into_iter()
                .map(|((wrapper, actor, hit), ranks)| {
                    serde_json::json!({
                        "wrapperId": wrapper, "minionId": actor, "hitActionId": hit,
                        "baseReferenceRanks": ranks,
                    })
                })
                .collect::<Vec<_>>();
            eprintln!(
                "SKILL_COVERAGE {}",
                serde_json::json!({
                    "id": row.id,
                    "name": row.name,
                    "scopedRanks": by_rank[0],
                    "intrinsicOnlyRanks": by_rank[1],
                    "resourceOnlyRanks": by_rank[2],
                    "recordedOnlyRanks": by_rank[3],
                    "timedActionIds": timing,
                    "observedTriggerRanks": observed_trigger_ranks,
                    "heraldScenarioRanks": herald_scenario_ranks,
                    "minionCommandBaseReferences": commands,
                    "sourceActions": actions,
                    "hasPinnedWeaponRow": attack,
                    "hasPinnedProxyWeaponRow": proxy_hit,
                })
            );
            totals[1] += usize::from(intrinsic);
            totals[2] += usize::from(attack);
            totals[3] += usize::from(intrinsic || attack);
            totals[4] += usize::from(resources);
            totals[5] += usize::from(evidence);
        }
        eprintln!(
            "selectable={} intrinsic={} checked_weapon={} combined_damage={} resource_data={} level_or_static_evidence={}",
            totals[0], totals[1], totals[2], totals[3], totals[4], totals[5]
        );
        assert_eq!(totals[0], 291);
        assert_eq!(projection_classes.iter().sum::<u32>(), evaluated);
        assert!(
            projection_classes[0] > 0 && projection_classes[1] > 0 && projection_classes[2] > 0
        );
        eprintln!(
            "legal_gem_level_rows={evaluated} scoped_calculation={} intrinsic_evidence={} resource_evidence={} recorded_effects={}",
            projection_classes[0],
            projection_classes[1],
            projection_classes[2],
            projection_classes[3]
        );
        eprintln!("exact action timing rows={exact_timing_rows}");
        assert!(exact_timing_rows > 500);
        eprintln!(
            "action_rank_pairs={action_rank_rows} exact_source_pairs={ranked_action_rows} no_exact_source_pairs={}",
            action_rank_rows - ranked_action_rows
        );
        assert!(action_rank_rows >= evaluated as usize);
        assert!(ranked_action_rows > 0);
        // Keep split command references measurable without promoting them to
        // ordinary damage, player hits, or sustained DPS coverage.
        eprintln!("minion_command_base_reference_pairs={command_rank_rows}");
        assert!(command_rank_rows > 0);
        eprintln!("herald_scenario_pairs={herald_scenario_pairs}");
        assert!(herald_scenario_pairs > 0);
        // An explicitly observed secondary effect must not satisfy the
        // ordinary/always-active display count or vanish from the coverage audit.
        assert_eq!(scoped_trigger_only, 1);
        // Blood is the one previously counted intrinsic skill moved into an
        // explicitly observed kill, not a disappearance of its source damage.
        // Lock that specific reclassification instead of relaxing the floor
        // for every other skill.
        assert_eq!(herald_intrinsic_to_scenario, 1);
        assert!(
            totals[1] >= 45 && totals[1] + scoped_trigger_only + herald_intrinsic_to_scenario >= 47,
            "intrinsic coverage regressed"
        );
        assert!(totals[2] >= 101, "weapon table coverage regressed");
        assert!(proxy_rows >= 3, "proxy weapon table coverage regressed");
        assert!(totals[4] >= 286, "resource projection coverage regressed");
        assert!(totals[5] == totals[0], "action evidence coverage regressed");
    }

    #[test]
    fn native_weapon_skill_curves_run_with_verified_equipment_across_legal_ranks() {
        use serde_json::Value;
        let path = catalog::default_release();
        let data = Catalog::new(&path);
        let weapon: Value =
            serde_json::from_str(include_str!("../../../calc/src/weapon-attack-data.json"))
                .unwrap();
        let mut bases = std::collections::BTreeMap::new();
        let passives = calc::skill_modifiers::HitModifiers::default();
        let mut gems = 0;
        let mut projections = 0;
        for (id, curve) in weapon["rows"].as_object().unwrap() {
            let Some(min) = data.planned_gem_minimum(id) else {
                continue;
            };
            let detail = data.skill_detail(id).unwrap();
            let candidates = curve["weapon_categories"].as_array().unwrap();
            let equipment = candidates
                .iter()
                .filter_map(Value::as_str)
                .find_map(|category| {
                    bases
                        .entry(category.to_owned())
                        .or_insert_with(|| {
                            catalog::codex_search_items(
                                &path,
                                catalog::ItemScope::Bases,
                                "",
                                Some(category),
                                catalog::ItemOrder::Name,
                            )
                            .unwrap()
                            .into_iter()
                            .filter_map(|row| data.gear_record(Slot::MainHand, &row.id))
                            .find(|row| {
                                row["properties"]["physical_damage_max"]
                                    .as_u64()
                                    .unwrap_or(0)
                                    > 0
                            })
                        })
                        .clone()
                })
                .unwrap_or_else(|| panic!("no verified weapon base for {id}: {candidates:?}"));
            let dual_only = curve["requires_dual_wield"] == true;
            let loadout = if dual_only {
                let id = equipment["catalog_id"]
                    .as_str()
                    .or_else(|| equipment["id"].as_str())
                    .expect("verified catalog main-hand ID");
                vec![
                    equipment.clone(),
                    data.gear_record(Slot::OffHand, id)
                        .expect("dual-wield catalog base also eligible in off hand"),
                ]
            } else {
                vec![equipment.clone()]
            };
            gems += 1;
            for base in u64::from(min)..=20 {
                let input = |equipment| calc::skill_system::Input {
                    detail: &detail,
                    base,
                    equipment: calc::skill_system::GearContext::from_recorded(equipment),
                    links: Some(&[]),
                    passives: &passives,
                };
                let group = calc::skill_system::evaluate_group(id, input(&loadout));
                if dual_only {
                    let one_hand = calc::skill_system::evaluate_group(id, input(&loadout[..1]));
                    assert!(
                        one_hand.damage.is_err(),
                        "{id}@{base} used one hand for a dual-only strike"
                    );
                    assert_eq!(
                        group.damage.as_ref().map(|report| report.parts.len()),
                        Ok(2),
                        "{id}@{base}"
                    );
                }
                if let Ok(scored) = group.damage {
                    let is_weapon =
                        |part: &calc::damage::PartReport| part.name.ends_with("weapon-base hit");
                    if scored.parts.iter().any(is_weapon) {
                        let missing = calc::skill_system::evaluate_group(id, input(&[]));
                        assert!(
                            !missing.damage.is_ok_and(|r| r.parts.iter().any(is_weapon)),
                            "{id}@{base} used an unequipped weapon"
                        );
                        assert!(
                            scored.parts.iter().filter(|p| is_weapon(p)).all(|p| p
                                .minimum
                                .is_finite()
                                && p.maximum.is_finite()
                                && p.maximum >= p.minimum
                                && p.dps.is_none()),
                            "{id}@{base}"
                        );
                        projections += 1;
                    }
                }
            }
        }
        eprintln!("checked weapon gems={gems}; evaluated weapon hit rank rows={projections}");
        assert!(gems >= 86 && projections > 600);
    }

    #[test]
    fn trap_weapon_requires_main_hand_and_does_not_change_other_set() {
        let path = catalog::default_release();
        let data = Catalog::new(&path);
        let trap = "Metadata/Items/Weapons/TwoHandWeapons/Traps/FourTrap1";
        let wand = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand1";
        let focus = "Metadata/Items/Armours/Focii/FourFocus1";
        let mut build = Workspace::default();
        build.equip_base(Slot::MainHand, Some(wand), &data).unwrap();
        build.equip_base(Slot::OffHand, Some(focus), &data).unwrap();
        assert!(build.equip_base(Slot::MainHand, Some(trap), &data).is_err());
        assert_eq!(build.loadout.equipped(Slot::MainHand), Some(wand));
        build.weapon_view = 2;
        assert!(build.equip_base(Slot::OffHand, Some(trap), &data).is_err());
        build.equip_base(Slot::MainHand, Some(trap), &data).unwrap();
        assert!(build.equip_base(Slot::OffHand, Some(focus), &data).is_err());
        let reopened = Workspace::from_json(&build.to_json(), &path).unwrap();
        assert_eq!(reopened.weapon_view, 2);
        assert_eq!(reopened.loadout.equipped(Slot::MainHand), Some(wand));
        assert_eq!(reopened.loadout.equipped(Slot::OffHand), Some(focus));
        let other = reopened.swap_gear.as_ref().unwrap();
        assert_eq!(other.equipped(Slot::MainHand), Some(trap));
        assert_eq!(other.equipped(Slot::OffHand), None);
    }

    #[test]
    fn dual_weapon_setup_roundtrips_and_only_applies_in_the_selected_set() {
        let path = catalog::default_release();
        let data = Catalog::new(&path);
        let mut build = Workspace::default();
        let base = |category| {
            catalog::codex_search_items(
                &path,
                catalog::ItemScope::Bases,
                "",
                Some(category),
                catalog::ItemOrder::Name,
            )
            .unwrap()
            .into_iter()
            .find(|row| {
                data.gear_record(Slot::MainHand, &row.id)
                    .is_some_and(|item| {
                        item["properties"]["physical_damage_max"]
                            .as_u64()
                            .unwrap_or(0)
                            > 0
                    })
            })
            .unwrap()
            .id
        };
        let mace = base("One Hand Maces");
        let sword = base("One Hand Swords");
        let sunder = catalog::search_gems(&path, catalog::Module::Skills, "Sunder")
            .unwrap()
            .into_iter()
            .find(|row| row.name == "Sunder" && data.planned_gem_minimum(&row.id).is_some())
            .unwrap()
            .id;
        let detail = data.skill_detail(&sunder).unwrap();
        build
            .equip_base(Slot::MainHand, Some(&mace), &data)
            .unwrap();
        assert!(
            build
                .equip_base(Slot::OffHand, Some(&sword), &data)
                .is_err()
        );
        build.equip_base(Slot::OffHand, Some(&mace), &data).unwrap();
        build.place_skill(0, &sunder, &data).unwrap();
        build.weapon_view = 2;
        build
            .equip_base(Slot::MainHand, Some(&mace), &data)
            .unwrap();
        let mut loaded = Workspace::from_json(&build.to_json(), &path).unwrap();
        let passives = calc::skill_modifiers::HitModifiers::default();
        let inspect = |w: &Workspace| {
            calc::skill_system::evaluate_group(
                &sunder,
                calc::skill_system::Input {
                    detail: &detail,
                    base: 20,
                    equipment: calc::skill_system::GearContext::from_selected_set(
                        calc::skill_system::ActiveWeaponSet::try_from(w.weapon_view).unwrap(),
                        &w.calculation_items(&path),
                    ),
                    links: Some(&[]),
                    passives: &passives,
                },
            )
            .damage
            .unwrap()
        };
        let single = inspect(&loaded);
        assert!(
            single
                .parts
                .iter()
                .any(|p| p.name.starts_with("Wave") && !p.name.contains("Off hand"))
        );
        assert!(!single.parts.iter().any(|p| p.name.contains("Off hand")));
        loaded.weapon_view = 1;
        let dual = inspect(&loaded);
        assert!(
            dual.parts
                .iter()
                .any(|p| p.name.contains("Wave · Main hand"))
        );
        assert!(
            dual.parts
                .iter()
                .any(|p| p.name.contains("Wave · Off hand"))
        );
        assert!(dual.parts.iter().all(|p| p.dps.is_none()));
    }

    #[test]
    fn exact_ring_capacity_and_legacy_rows_survive_reload() {
        let root = catalog::default_release();
        let c = Catalog::new(&root);
        let mut w = Workspace::default();
        let ids = [
            "Entangle",
            "Spark",
            "Fireball",
            "Frostbolt",
            "Arc",
            "Flameblast",
            "Comet",
            "Incinerate",
            "Frost Wall",
            "Orb of Storms",
            "Volcano",
        ]
        .map(|name| {
            catalog::search(&root, catalog::Module::Skills, name)
                .unwrap()
                .into_iter()
                .find(|e| e.name == name && c.socketable_skill(&e.id).is_some())
                .unwrap_or_else(|| panic!("missing socketable {name}"))
                .id
        });
        for (i, id) in ids[..9].iter().enumerate() {
            w.place_skill(i, id, &c).unwrap();
        }
        assert_eq!(w.skill_slots(&c).capacity, 9);
        assert!(w.place_skill(9, &ids[9], &c).is_err());
        let mut old = w.clone();
        let drain = "Metadata/Items/Gem/SkillGemManaDrain";
        old.loadout = old.loadout.set_skill_group(9, drain, &c).unwrap();
        assert_eq!(old.skill_slots(&c).rows[9], SlotState::GrantedSkill);
        assert!(old.place_skill(9, &ids[9], &c).is_err());
        assert_eq!(Workspace::from_json(&old.to_json(), &root).unwrap(), old);
        assert!(w.place_skill(1, &ids[0], &c).is_err());
        assert!(w.place_skill(0, ITEM_TRIGGERED_SPARK, &c).is_err());
        assert!(
            c.socketable_skill("Metadata/Items/Gems/SkillGemSpark")
                .is_some()
        );
        w.equip_base(Slot::RingLeft, Some(UNSET_RING), &c).unwrap();
        w.place_skill(9, &ids[9], &c).unwrap();
        assert_eq!(w.skill_slots(&c).capacity, 10);
        w.equip_base(Slot::RingRight, Some(UNSET_RING), &c).unwrap();
        w.place_skill(10, &ids[10], &c).unwrap();
        assert_eq!(w.skill_slots(&c).capacity, 11);
        w.equip_base(Slot::RingLeft, None, &c).unwrap();
        assert_eq!(w.skill_slots(&c).rows[10], SlotState::Overflow);
        assert_eq!(Workspace::from_json(&w.to_json(), &root).unwrap(), w);
        w.equip_base(Slot::RingLeft, Some(BURSTING_DECAY), &c)
            .unwrap();
        assert_eq!(w.skill_slots(&c).used, 11);

        let legacy = Draft::default()
            .set_skill_group(0, &ids[0], &c)
            .unwrap()
            .set_skill_group(1, &ids[0], &c)
            .unwrap()
            .set_skill_group(2, ITEM_TRIGGERED_SPARK, &c)
            .unwrap();
        let w = Workspace {
            loadout: legacy,
            ..Default::default()
        };
        let w = Workspace::from_json(&w.to_json(), &root).unwrap();
        assert_eq!(
            w.skill_slots(&c).rows,
            [
                SlotState::Equipped,
                SlotState::Duplicate,
                SlotState::GrantedSkill
            ]
        );
    }
}
