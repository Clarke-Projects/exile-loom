//! Headless snapshot adapter for the shared group evaluator. Drafts already
//! supply the same exact-ID calculation inputs from their selected loadout.
use calc::damage::{Basis, PartReport, SkillReport};
use serde_json::Value;

fn array(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

// The independently verified source snapshot has a content-addressed
// directory identity. Historical compiled actor reports cannot be reused
// under this selected ruleset, even when a gem has the same stable ID.
fn current_source(root: &std::path::Path) -> bool {
    root.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with("poe2-") && n.contains("-native-source-"))
}

pub fn source_minion_rage_cap(release: &std::path::Path) -> Option<u16> {
    // Exact catalog grant currently proven by the versioned source adapter.
    let c = builds::drafts::Catalog::new(release);
    calc::minions::minion_base_rage_cap(
        &c.skill_detail("Metadata/Items/Gems/SkillGemSkeletalReaver")?,
    )
}

pub fn source_ice_armour_available(release: &std::path::Path) -> bool {
    let c = builds::drafts::Catalog::new(release);
    c.skill_detail("Metadata/Items/Gems/SkillGemSkeletalFrostMage")
        .is_some_and(|d| d["sourceMinionIceArmour"]["schema"] == 1)
}
pub fn validate_ice_armour_reference(
    release: &std::path::Path,
    hit: Option<f64>,
) -> Result<(), String> {
    if let Some(hit) = hit {
        if !hit.is_finite() || !(0. ..=1e9).contains(&hit) {
            return Err("Invalid explicit Ice Armour hit reference.".into());
        }
        if !source_ice_armour_available(release) {
            return Err("The selected source has no verified Ice Armour reference.".into());
        }
    }
    Ok(())
}

pub fn validate_minion_rage(release: &std::path::Path, value: Option<u16>) -> Result<(), String> {
    if let Some(value) = value {
        let cap = source_minion_rage_cap(release)
            .ok_or("The selected source has no verified base-Rage reference.")?;
        if value > cap {
            return Err(format!(
                "Selected minion Rage {value} exceeds verified base cap {cap}."
            ));
        }
    }
    Ok(())
}

pub fn evaluate_snapshot_groups(
    data: &Value,
    root: &std::path::Path,
    options: calc::minions::MinionOptions,
) -> Vec<SkillReport> {
    catalog_groups(
        data,
        if current_source(root) {
            Vec::new()
        } else {
            calc::damage::evaluate_actor_groups(data, options)
        },
        root,
        options,
    )
}

/// Verified plan metadata, not a count measured in-game.
#[derive(Clone, Debug)]
pub struct WorkspaceMinionCount {
    gem: String,
    count: u16,
    set: calc::skill_system::ActiveWeaponSet,
}

impl WorkspaceMinionCount {
    /// Keep a roster count on its basic action only. A command, proxy, or
    /// linked Demon Magus hit never becomes a second copy of this roster.
    pub fn attach(&self, report: &mut SkillReport) {
        use calc::damage::{Actor, DpsKind};
        if report.actor != Actor::Minion || report.group_id != self.gem {
            return;
        }
        let [part] = report.parts.as_slice() else {
            return;
        };
        let bound_basic = self.gem == builds::drafts::BIND_SPECTRE
            && part.name == "Basic Attack"
            && part.kind == Basis::DraftSubtotal;
        if part.dps_kind != Some(DpsKind::PerMinionAction) && !bound_basic {
            return;
        }
        report.count = Some(u64::from(self.count));
        let set = match self.set {
            calc::skill_system::ActiveWeaponSet::I => "I",
            calc::skill_system::ActiveWeaponSet::II => "II",
        };
        let source = format!(
            "Explicit planned minion count: {} · Weapon Set {set}.",
            self.count
        );
        if !report.sources.contains(&source) {
            report.sources.push(source);
        }
    }
}

/// Read the exact equipped group and the same weapon set as its calculation.
/// Missing and explicit zero remain distinct; no catalog/default or capacity
/// numbers are used as selected/summoned counts.
pub fn workspace_minion_count(
    draft: &builds::drafts::Workspace,
    set: calc::skill_system::ActiveWeaponSet,
    catalog: &builds::drafts::Catalog<'_>,
    group_id: &str,
) -> Option<WorkspaceMinionCount> {
    use builds::drafts::skill_slots::SlotState;
    use calc::skill_system::ActiveWeaponSet;
    let index = match set {
        ActiveWeaponSet::I => 1,
        ActiveWeaponSet::II => 2,
    };
    if draft.weapon_view != index {
        return None;
    }
    let mut groups = draft
        .loadout
        .groups()
        .iter()
        .enumerate()
        .filter(|(_, group)| group.gem() == group_id);
    let (slot, _) = groups.next()?;
    if groups.next().is_some()
        || draft.skill_slots(catalog).rows.get(slot) != Some(&SlotState::Equipped)
    {
        return None;
    }
    let count = draft.reservation_count(index, group_id)?;
    match catalog.companion_capacity(group_id) {
        Ok(Some(cap))
            if (cap.pack && count > 0)
                || draft.companion_roster_conflict(index, catalog).is_some() =>
        {
            return None;
        }
        Err(_) => return None,
        _ => {}
    }
    Some(WorkspaceMinionCount {
        gem: group_id.into(),
        count,
        set,
    })
}

/// The same catalog and passive proof used by native planned gem groups.
/// Missing rank/links are not promoted to known damage. Each returned result
/// belongs to the selected saved workspace and its explicit weapon set.
pub fn evaluate_workspace_groups(
    workspace: &builds::drafts::Workspace,
    release: &std::path::Path,
    class: &str,
    ascendancy: &str,
    route: Option<&Value>,
) -> Result<Vec<SkillReport>, Box<dyn std::error::Error>> {
    evaluate_workspace_groups_with_options(
        workspace,
        release,
        class,
        ascendancy,
        route,
        Default::default(),
    )
}

pub fn evaluate_workspace_groups_with_options(
    workspace: &builds::drafts::Workspace,
    release: &std::path::Path,
    class: &str,
    ascendancy: &str,
    route: Option<&Value>,
    minion_options: calc::minions::MinionOptions,
) -> Result<Vec<SkillReport>, Box<dyn std::error::Error>> {
    evaluate_workspace_groups_with_campaign(
        workspace,
        release,
        class,
        ascendancy,
        route,
        None,
        minion_options,
    )
}
pub fn evaluate_workspace_groups_with_campaign(
    workspace: &builds::drafts::Workspace,
    release: &std::path::Path,
    class: &str,
    ascendancy: &str,
    route: Option<&Value>,
    campaign: Option<&Value>,
    mut minion_options: calc::minions::MinionOptions,
) -> Result<Vec<SkillReport>, Box<dyn std::error::Error>> {
    validate_minion_rage(release, minion_options.minion_base_rage)?;
    validate_ice_armour_reference(release, minion_options.ice_armour_recipient_hit)?;
    minion_options.character_attributes =
        workspace_command_attributes(workspace, release, class, ascendancy, route, campaign);
    use builds::drafts::{Catalog, skill_slots::SlotState};
    use calc::skill_system::{self, ActiveWeaponSet};
    let catalog = Catalog::new(release);
    let tree = catalog::tree_for(release, class, Some(ascendancy))?;
    let graph =
        passives::RouteGraph::with_ascendancy(&tree, class, ascendancy).map_err(|e| e.note())?;
    let route = route
        .map(passives::RouteState::from_json)
        .transpose()?
        .unwrap_or_default();
    graph.validate(&route).map_err(|e| e.note())?;
    let weapon_graph = workspace
        .weapon_scope
        .as_ref()
        .map(|_| {
            builds::drafts::scoped_weapon_graph(release, &tree, class, workspace.jewels.as_ref())
        })
        .transpose()?;
    let set = ActiveWeaponSet::try_from(workspace.weapon_view)?;
    let active =
        crate::saved_calculation::active_passives(workspace, &route, weapon_graph.as_ref())?;
    let items = crate::workspace_equipment::project(workspace, release, &tree, &active)?;
    let mods = workspace_hit_modifiers(
        workspace,
        release,
        &tree,
        &active,
        weapon_graph.as_ref(),
        None,
    )?;
    let diagnostics = workspace.loadout.validate(&catalog)?;
    let slots = workspace.skill_slots(&catalog);
    let mut reports = Vec::new();
    for (i, g) in workspace.loadout.groups().iter().enumerate() {
        if slots.rows.get(i) != Some(&SlotState::Equipped) {
            continue;
        }
        let minimum = catalog.planned_gem_minimum(g.gem());
        // Unlike the native preview for missing base levels, this saved-model
        // response promises verified saved ranks only.
        let Some(level) = g.level().filter(|n| minimum.is_none_or(|m| *n >= m)) else {
            continue;
        };
        let Some(detail) = catalog.skill_detail(g.gem()) else {
            continue;
        };
        let verified = !diagnostics.iter().any(|e| e.group == i);
        let exact = g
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
            .map(|(id, name, detail)| calc::skill_resources::Support {
                id,
                name,
                detail: detail.as_ref(),
            })
            .collect::<Vec<_>>();
        let input = skill_system::Input {
            detail: &detail,
            base: u64::from(level),
            equipment: items.context(),
            links: verified.then_some(links.as_slice()),
            passives: &mods,
        };
        let group_reports = if g.gem() == builds::drafts::BIND_SPECTRE {
            let summon = catalog.skill_detail(calc::spectre_projectile::SUMMON);
            bound_spectre_action(
                g.gem(),
                workspace.bound_spectre(),
                summon.as_ref(),
                &input,
                minion_options,
            )
            .into_iter()
            .collect::<Vec<_>>()
        } else {
            let Some(name) = catalog.gem_label(g.gem(), false) else {
                continue;
            };
            project_group_reports(
                g.gem(),
                &name,
                &detail,
                skill_system::evaluate_group_with_options(g.gem(), input, minion_options),
            )
        };
        for mut report in group_reports {
            if let Some(roster) = workspace_minion_count(workspace, set, &catalog, g.gem()) {
                roster.attach(&mut report);
            }
            reports.push(report);
        }
    }
    if let Some(grant) =
        workspace_hound_grant(workspace, &tree, &route, &catalog, items.context(), &mods)
        && let Some(damage) = grant.damage
    {
        reports.push(damage);
    }
    reports.extend(
        workspace_granted_commands(
            workspace,
            &tree,
            class,
            ascendancy,
            &route,
            GrantedCommandContext {
                catalog: &catalog,
                equipment: items.context(),
                passives: &mods,
                options: minion_options,
            },
        )
        .into_iter()
        .filter_map(|view| view.damage),
    );
    for grant in workspace.item_grant_views(workspace.weapon_view, &catalog) {
        if let Some(report) = workspace_item_grant_damage_with_options(
            &grant,
            &catalog,
            items.context(),
            &mods,
            minion_options,
        ) {
            reports.push(report);
        }
    }
    Ok(reports)
}

/// A recorded effective item-granted rank uses the same shared hit engine.
/// The exact owner proof and validated links come from Workspace; ambiguous
/// instances with the same skill ID remain visible but not combined.
pub fn workspace_item_grant_damage(
    grant: &builds::drafts::item_grants::View,
    catalog: &builds::drafts::Catalog<'_>,
    gear: calc::skill_system::GearContext<'_>,
    passives: &calc::skill_modifiers::HitModifiers,
) -> Option<SkillReport> {
    workspace_item_grant_damage_with_options(grant, catalog, gear, passives, Default::default())
}
pub fn workspace_item_grant_damage_with_options(
    grant: &builds::drafts::item_grants::View,
    catalog: &builds::drafts::Catalog<'_>,
    gear: calc::skill_system::GearContext<'_>,
    passives: &calc::skill_modifiers::HitModifiers,
    options: calc::minions::MinionOptions,
) -> Option<SkillReport> {
    if !grant.unique_action {
        return None;
    }
    let rank = u64::from(grant.rank?);
    let id = &grant.owner.skill_id;
    let detail = catalog.skill_detail(id)?;
    let exact = grant
        .supports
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
        .map(|(id, name, detail)| calc::skill_resources::Support {
            id,
            name,
            detail: detail.as_ref(),
        })
        .collect::<Vec<_>>();
    let result = calc::skill_system::evaluate_group_with_options(
        id,
        calc::skill_system::Input {
            detail: &detail,
            base: rank,
            equipment: gear.with_recorded_item_rank(),
            links: Some(&links),
            passives,
        },
        options,
    );
    let mut reports = project_group_reports(id, &grant.skill_name, &detail, result);
    if reports.len() != 1 {
        return None;
    }
    let mut r = reports.pop()?;
    r.sources.push(format!(
        "Exact item grant: {} · {} · recorded effective rank {rank}.",
        grant.item_name,
        grant.owner.slot.key()
    ));
    Some(r)
}

/// App-wide selected-source class command workbench view. Both UI entry
/// points and saved-build reports consume the same verified scope.
#[derive(Clone, Debug)]
pub struct GrantedCommandView {
    pub grant: builds::drafts::granted_command::GrantedCommand,
    pub base: Option<u64>,
    pub damage: Option<SkillReport>,
}
type CommandLink = (String, String, Option<Value>);
fn command_links(ids: &[String], c: &builds::drafts::Catalog<'_>) -> Vec<CommandLink> {
    ids.iter()
        .map(|id| {
            (
                id.clone(),
                c.gem_label(id, true).unwrap_or_else(|| id.clone()),
                c.support_detail(id),
            )
        })
        .collect()
}
fn command_supports(rows: &[CommandLink]) -> Vec<calc::skill_resources::Support<'_>> {
    rows.iter()
        .map(|(id, name, detail)| calc::skill_resources::Support {
            id,
            name,
            detail: detail.as_ref(),
        })
        .collect()
}
#[derive(Clone, Copy)]
pub struct GrantedCommandContext<'a> {
    pub catalog: &'a builds::drafts::Catalog<'a>,
    pub equipment: calc::skill_system::GearContext<'a>,
    pub passives: &'a calc::skill_modifiers::HitModifiers,
    pub options: calc::minions::MinionOptions,
}
fn project_granted_command(
    grant: &builds::drafts::granted_command::GrantedCommand,
    character_level: u64,
    context: GrantedCommandContext<'_>,
    link_ids: &impl Fn(&str) -> Option<Vec<String>>,
) -> Option<SkillReport> {
    let GrantedCommandContext {
        catalog,
        equipment,
        passives,
        options,
    } = context;
    let detail = catalog.skill_detail(grant.gem())?;
    let owner = catalog.skill_detail(grant.owner_gem())?;
    let base = grant.base_rank(character_level, catalog)?;
    let owner_base = grant.owner_base_rank(character_level, catalog)?;
    let links = command_links(&link_ids(grant.gem())?, catalog);
    let owner_links = command_links(&link_ids(grant.owner_gem())?, catalog);
    let links = command_supports(&links);
    let owner_links = command_supports(&owner_links);
    let input = calc::skill_system::Input {
        detail: &detail,
        base,
        equipment,
        links: Some(&links),
        passives,
    };
    let owner_input = calc::skill_system::Input {
        detail: &owner,
        base: owner_base,
        equipment,
        links: Some(&owner_links),
        passives,
    };
    let command = calc::minion_commands::checked_granted_command(&input, &owner_input, options)?;
    Some(SkillReport {
        minion_defences: None,
        group_id: grant.gem().into(),
        name: catalog.gem_label(grant.gem(), false)?,
        actor: calc::damage::Actor::Minion,
        effective_level: command.effective_rank,
        count: None,
        repeatable: None,
        parts: Vec::new(),
        minion_command: Some(command),
        sources: vec![format!(
            "Verified allocated command node {} and owning summon node {}; no additional minion or automatic use rate.",
            grant.node(),
            grant.owner_node()
        )],
    })
}

pub fn workspace_command_attributes(
    workspace: &builds::drafts::Workspace,
    release: &std::path::Path,
    class: &str,
    ascendancy: &str,
    route: Option<&Value>,
    campaign: Option<&Value>,
) -> Option<[i64; 3]> {
    // Only the allocated source-verified attribute-scaling grant requires a character sheet pass.
    if class != "Mercenary" || ascendancy != "Tactician" {
        return None;
    }
    let (sheet, _) = crate::saved_calculation::evaluate_saved_workspace(
        workspace, release, class, ascendancy, route, campaign,
    )
    .ok()?;
    Some(sheet.attributes)
}
pub fn workspace_granted_commands(
    workspace: &builds::drafts::Workspace,
    tree: &catalog::Tree,
    class: &str,
    ascendancy: &str,
    route: &passives::RouteState,
    context: GrantedCommandContext<'_>,
) -> Vec<GrantedCommandView> {
    use builds::drafts::granted_command::GrantedCommand;
    let catalog = context.catalog;
    let Ok(diagnostics) = workspace.loadout.validate(catalog) else {
        return Vec::new();
    };
    let ids = |id: &str| {
        let mut rows = workspace
            .loadout
            .groups()
            .iter()
            .enumerate()
            .filter(|(_, group)| group.gem() == id);
        let Some((index, group)) = rows.next() else {
            return Some(Vec::new());
        };
        if rows.next().is_some() || diagnostics.iter().any(|d| d.group == index) {
            return None;
        }
        Some(group.supports().to_vec())
    };
    GrantedCommand::allocated(tree, class, ascendancy, route, catalog)
        .into_iter()
        .map(|grant| {
            let base = workspace
                .level
                .and_then(|n| grant.base_rank(u64::from(n), catalog));
            let damage = workspace
                .level
                .and_then(|n| project_granted_command(&grant, u64::from(n), context, &ids));
            GrantedCommandView {
                grant,
                base,
                damage,
            }
        })
        .collect()
}

fn snapshot_granted_commands(
    data: &Value,
    root: &std::path::Path,
    catalog: &builds::drafts::Catalog<'_>,
    equipment: calc::skill_system::GearContext<'_>,
    passives: &calc::skill_modifiers::HitModifiers,
    options: calc::minions::MinionOptions,
) -> Option<Vec<SkillReport>> {
    use builds::drafts::granted_command::GrantedCommand;
    let class = data["character_class"].as_str()?;
    let ascendancy = data["ascendancy"].as_str()?;
    let tree = catalog::tree_for(root, class, Some(ascendancy)).ok()?;
    let graph = passives::RouteGraph::with_ascendancy(&tree, class, ascendancy).ok()?;
    let route = graph.seed_snapshot(&data["tree"]).ok()?;
    let level = data["level"].as_u64()?;
    let mut options = options;
    if class == "Mercenary" && ascendancy == "Tactician" {
        options.character_attributes = (|| {
            let (chosen, unassigned) = graph.attributes(&route).ok()?;
            let active = route.all_allocated();
            let nodes = tree
                .nodes
                .iter()
                .filter(|n| {
                    active.contains(&n.id)
                        && (graph.attribute_point_value(&n.id).is_none()
                            || !route.attributes.contains_key(&n.id))
                })
                .map(|n| {
                    let raw: Value = serde_json::from_str(&n.raw).ok()?;
                    Some(calc::draft_sheet::PassiveInput {
                        id: n.id.clone(),
                        name: n.name.clone(),
                        stats: array(&raw["stats"])
                            .iter()
                            .filter_map(Value::as_str)
                            .map(crate::game_text::clean_game_text)
                            .collect(),
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            Some(
                calc::draft_sheet::evaluate(calc::draft_sheet::Input {
                    class: catalog::class_attributes(root, class).ok()?,
                    level: level.try_into().ok(),
                    chosen,
                    unassigned,
                    ordinary: &nodes,
                    campaign: Default::default(),
                    mana_from_one_sixth_of_life: false,
                    gear: equipment,
                })
                .ok()?
                .attributes,
            )
        })();
    }
    let context = GrantedCommandContext {
        catalog,
        equipment,
        passives,
        options,
    };
    let ids = |id: &str| {
        let mut rows = array(&data["gems"]).iter().filter(|g| g["id"] == id);
        let Some(group) = rows.next() else {
            return Some(Vec::new());
        };
        if rows.next().is_some()
            || group["origin"]
                .as_str()
                .is_some_and(|origin| origin != "ascendancy")
        {
            return None;
        }
        snapshot_support_ids(group, id, catalog)
    };
    Some(
        GrantedCommand::allocated(&tree, class, ascendancy, &route, catalog)
            .iter()
            .filter_map(|grant| project_granted_command(grant, level, context, &ids))
            .collect(),
    )
}

/// An independently granted skill is not a main skill slot. Capacity is
/// the grant's maximum, not a measured or selected active minion count.
pub struct HoundGrant {
    pub capacity: u64,
    pub base: Option<u64>,
    pub damage: Option<SkillReport>,
}

pub fn workspace_hound_grant(
    workspace: &builds::drafts::Workspace,
    tree: &catalog::Tree,
    route: &passives::RouteState,
    catalog: &builds::drafts::Catalog<'_>,
    gear: calc::skill_system::GearContext<'_>,
    passives: &calc::skill_modifiers::HitModifiers,
) -> Option<HoundGrant> {
    use crate::ascendancy_grants::{HOUND_GEM, infernal_hound_roster};
    let capacity = infernal_hound_roster(tree, route, catalog)?;
    let detail = catalog.skill_detail(HOUND_GEM)?;
    let base = workspace
        .level
        .and_then(|n| calc::minions::infernal_hound_grant_level_for(&detail, u64::from(n)));
    let damage = base.and_then(|base| {
        let grant = workspace.hound_group_index();
        if grant.is_none()
            && workspace
                .loadout
                .groups()
                .iter()
                .any(|g| builds::drafts::hound_grant::is_hound(g.gem()))
        {
            return None;
        }
        let ids = grant.map_or(&[][..], |i| workspace.loadout.groups()[i].supports());
        if let Some(i) = grant
            && workspace
                .loadout
                .validate(catalog)
                .ok()?
                .iter()
                .any(|d| d.group == i)
        {
            return None;
        }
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
            .map(|(id, name, detail)| calc::skill_resources::Support {
                id,
                name,
                detail: detail.as_ref(),
            })
            .collect::<Vec<_>>();
        let input = calc::skill_system::Input {
            detail: &detail,
            base,
            equipment: gear,
            links: Some(&links),
            passives,
        };
        let mut r = calc::damage::checked_infernal_hound_basic(
            u64::from(workspace.level?),
            &input,
            Default::default(),
        )?;
        r.sources.push(format!(
            "Verified grant capacity {capacity}; not an active count."
        ));
        if let Some(count) = workspace.reservation_count(workspace.weapon_view, HOUND_GEM) {
            if u64::from(count) <= capacity {
                r.count = Some(u64::from(count));
                r.sources.push(format!(
                    "Explicit planned Hound count {count} in Weapon Set {}.",
                    workspace.weapon_view
                ));
            } else {
                r.sources.push(
                    "Saved Hound roster exceeds the current grant capacity; aggregate unavailable."
                        .into(),
                );
            }
        }
        Some(r)
    });
    Some(HoundGrant {
        capacity,
        base,
        damage,
    })
}

/// Shared active-node hit modifiers, with radius effects and exact catalog IDs.
pub fn workspace_hit_modifiers(
    workspace: &builds::drafts::Workspace,
    release: &std::path::Path,
    data: &catalog::Tree,
    active: &std::collections::BTreeSet<String>,
    graph: Option<&passives::weapon_sets::WeaponGraph>,
    jewel_context: Option<&passives::jewels::JewelContext>,
) -> Result<calc::skill_modifiers::HitModifiers, Box<dyn std::error::Error>> {
    let projection = crate::saved_calculation::effective_passives(
        workspace,
        release,
        data,
        graph,
        active,
        jewel_context,
    )?;
    Ok(calc::skill_modifiers::HitModifiers::from_allocated(
        projection
            .lines()
            .map(|row| (row.id.as_str(), row.name.as_str(), row.stats.as_slice())),
    ))
}

#[cfg(test)]
mod roster_tests {
    use super::*;
    use builds::drafts::{Catalog, Workspace};
    use calc::{
        damage::{Actor, DpsKind},
        skill_system::{ActiveWeaponSet, GearContext, Input},
    };

    const BRUTE: &str = "Metadata/Items/Gems/SkillGemSkeletalBrute";
    const MAGE: &str = "Metadata/Items/Gems/SkillGemSkeletalFrostMage";

    #[test]
    fn sniper_uses_verified_actor_attack_time_and_explicit_set_roster() {
        const SNIPER: &str = "Metadata/Items/Gems/SkillGemSkeletalSniper";
        let root = catalog::default_release();
        let c = Catalog::new(&root);
        let mut w = Workspace::default();
        w.place_skill(0, SNIPER, &c).unwrap();
        w.set_planned_gem_level(0, Some(20), &c).unwrap();
        w.record_reservation(1, SNIPER, Some(5), &c).unwrap();
        w.record_reservation(2, SNIPER, Some(2), &c).unwrap();
        for (set, count) in [(1, 5), (2, 2)] {
            w.weapon_view = set;
            let reports =
                evaluate_workspace_groups(&w, &root, "Witch", "Infernalist", None).unwrap();
            let report = reports.iter().find(|r| r.group_id == SNIPER).unwrap();
            let part = &report.parts[0];
            assert_eq!(report.count, Some(count));
            // Shared minion action-rate contract retains the displayed two-decimal rate.
            assert_eq!(part.rate.unwrap(), 0.67);
            assert_eq!(part.dps_kind, Some(DpsKind::PerMinionAction));
            assert!((part.dps.unwrap() - part.average.unwrap() * 0.67).abs() < 1e-8);
            assert!(report.parts.iter().all(|p| p.name == "Basic Attack"));
        }
        w.record_reservation(2, SNIPER, None, &c).unwrap();
        assert_eq!(
            evaluate_workspace_groups(&w, &root, "Witch", "Infernalist", None).unwrap()[0].count,
            None
        );
    }

    #[test]
    #[ignore = "requires independently activated current actor-source v10 fixture"]
    fn current_hound_grant_uses_versioned_rank_and_damage() {
        let root = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
        catalog::verify_rule_catalog(&root).unwrap();
        let tree = catalog::tree_for(&root, "Witch", Some("Infernalist")).unwrap();
        let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
        let c = Catalog::new(&root);
        let mut route = passives::RouteState::default();
        for id in ["39470", "17754"] {
            route = graph.toggle(&route, id).unwrap();
        }
        let proof = builds::drafts::hound_grant::HoundGrant::checked(
            &tree,
            "Witch",
            "Infernalist",
            &route,
            &c,
        )
        .unwrap();
        let mut w = Workspace::default();
        w.level = Some(84);
        let id = crate::ascendancy_grants::HOUND_GEM;
        w.record_hound_count(proof, 1, Some(1), &c).unwrap();
        let scores =
            evaluate_workspace_groups(&w, &root, "Witch", "Infernalist", Some(&route.to_json()))
                .unwrap();
        let r = scores.iter().find(|r| r.group_id == id).unwrap();
        assert_eq!(r.effective_level, 19);
        assert_eq!(r.name, "Summon Infernal Hound");
        assert_eq!(r.count, Some(1));
        assert_eq!(r.parts[0].rate, Some(1.33));
        assert_eq!([r.parts[0].minimum, r.parts[0].maximum], [157., 292.]);
        assert!(
            r.sources
                .iter()
                .any(|s| s.contains("Exact selected-version minion ownership"))
        );
        assert_eq!(r.minion_defences.as_ref().unwrap().monster_level, Some(38));
        assert_eq!(w.skill_slots(&c).used, 0);
        let rows = route
            .all_allocated()
            .iter()
            .map(|id| serde_json::json!({"id":id,"allocation":"asc"}))
            .collect::<Vec<_>>();
        let mut snapshot = serde_json::json!({"character_class":"Witch",
            "ascendancy":"Infernalist","level":84,"tree":rows,
            "gems":[{"id":id,"origin":"ascendancy","links":[],"count":1}]});
        let project = |s: &Value| {
            catalog_groups_projected(
                s,
                Vec::new(),
                &root,
                Default::default(),
                GearContext::from_recorded(&[]),
            )
        };
        let snapshot_reports = project(&snapshot);
        let sr = snapshot_reports.iter().find(|r| r.group_id == id).unwrap();
        assert_eq!(sr.effective_level, r.effective_level);
        assert_eq!(sr.count, r.count);
        assert_eq!([sr.parts[0].minimum, sr.parts[0].maximum], [157., 292.]);
        assert_eq!(sr.minion_defences.as_ref().unwrap().monster_level, Some(38));
        if let Some(expected) = &r.minion_command {
            let actual = sr.minion_command.as_ref().unwrap();
            assert_eq!(actual.effective_rank, expected.effective_rank);
            assert_eq!(actual.parts[0].hit_range, expected.parts[0].hit_range);
        }
        snapshot["gems"] = serde_json::json!([]);
        let sr = project(&snapshot);
        assert!(
            sr.iter()
                .find(|r| r.group_id == id)
                .unwrap()
                .count
                .is_none()
        );
        snapshot["tree"] = serde_json::json!([{"id":"17754","allocation":"asc"}]);
        assert!(!project(&snapshot).iter().any(|r| r.group_id == id));
        let detail = c.skill_detail(id).unwrap();
        assert_eq!(
            calc::minions::infernal_hound_grant_roster_for(&detail),
            Some(1)
        );
        if detail.get("sourceMinionCommands").is_some() {
            let command = r.minion_command.as_ref().unwrap();
            assert_eq!(command.effective_rank, 19);
            assert_eq!(command.parts[0].hit_range, [1434., 2151.]);
            assert_eq!(command.base_mana, Some(8.));
            assert_eq!(r.parts.len(), 1);
        }
        let mut changed = detail.clone();
        let grant = changed["effects"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|e| e["id"] == "SummonInfernalHoundPlayer")
            .unwrap();
        grant["levels"]["20"]["reservations"] = serde_json::json!({"Spirit": 10});
        assert_eq!(
            calc::minions::infernal_hound_grant_roster_for(&changed),
            None
        );
        let mut changed = detail.clone();
        changed["sourceRequirements"]["19"]["level"] = serde_json::json!(85);
        assert_eq!(
            calc::minions::infernal_hound_grant_level_for(&changed, 84),
            Some(18)
        );
        changed["sourceRequirements"]["19"]["level"] = serde_json::Value::Null;
        assert_eq!(
            calc::minions::infernal_hound_grant_level_for(&changed, 84),
            None
        );
    }

    #[test]
    fn hound_granted_rank_and_basic_action_follow_validated_route_not_skill_slots() {
        let root = catalog::default_release();
        let tree = catalog::tree_for(&root, "Witch", Some("Infernalist")).unwrap();
        let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
        let mut route = passives::RouteState::default();
        let mut w = Workspace::default();
        w.level = Some(84);
        assert!(
            evaluate_workspace_groups(&w, &root, "Witch", "Infernalist", None)
                .unwrap()
                .is_empty()
        );
        for id in ["39470", "17754", "770", "10694"] {
            route = graph.toggle(&route, id).unwrap();
        }
        let raw = route.to_json();
        for set in [1, 2] {
            w.weapon_view = set;
            let scores =
                evaluate_workspace_groups(&w, &root, "Witch", "Infernalist", Some(&raw)).unwrap();
            assert_eq!(scores.len(), 1);
            let report = &scores[0];
            assert_eq!(report.group_id, crate::ascendancy_grants::HOUND_GEM);
            assert_eq!(report.effective_level, 19);
            assert_eq!(report.parts[0].rate, Some(1.33));
            assert!(report.parts[0].dps.unwrap() > 0.);
            assert!(report.count.is_none());
            assert!(report.minion_roster_dps().is_none());
            assert!(report.sources.iter().any(|s| s.contains("capacity 3")));
            assert_eq!(w.skill_slots(&Catalog::new(&root)).used, 0);
            let conditions =
                crate::condition_report::workspace(&w, &root, "Witch", "Infernalist", Some(&raw))
                    .unwrap();
            assert!(
                conditions
                    .groups
                    .iter()
                    .any(|g| g.id == crate::ascendancy_grants::HOUND_GEM
                        && g.actor == "minion"
                        && !g.hits.is_empty())
            );
        }
        w.level = None;
        assert!(
            evaluate_workspace_groups(&w, &root, "Witch", "Infernalist", Some(&raw))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn checked_hound_links_and_saved_counts_survive_reopen_and_route_refund() {
        use builds::drafts::hound_grant::{HOUND_GEM, HoundGrant};
        let root = catalog::default_release();
        let tree = catalog::tree_for(&root, "Witch", Some("Infernalist")).unwrap();
        let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
        let c = Catalog::new(&root);
        let mut route = passives::RouteState::default();
        for id in ["39470", "17754"] {
            route = graph.toggle(&route, id).unwrap();
        }
        let one = route.clone();
        let one_proof = HoundGrant::checked(&tree, "Witch", "Infernalist", &one, &c).unwrap();
        for id in ["770", "10694"] {
            route = graph.toggle(&route, id).unwrap();
        }
        let proof = HoundGrant::checked(&tree, "Witch", "Infernalist", &route, &c).unwrap();
        let mut w = Workspace::default();
        w.level = Some(84);
        assert!(w.record_hound_count(one_proof, 1, Some(3), &c).is_err());
        assert!(w.loadout.groups().is_empty());
        let baseline =
            evaluate_workspace_groups(&w, &root, "Witch", "Infernalist", Some(&route.to_json()))
                .unwrap()[0]
                .parts[0]
                .dps
                .unwrap();
        w.set_hound_support(
            proof,
            0,
            Some("Metadata/Items/Gems/SupportGemMeatShieldTwo"),
            &c,
        )
        .unwrap();
        w.record_hound_count(proof, 1, Some(3), &c).unwrap();
        w.record_hound_count(proof, 2, Some(1), &c).unwrap();
        assert_eq!(w.skill_slots(&c).used, 0);
        let mut restored = Workspace::from_json(&w.to_json(), &root).unwrap();
        assert_eq!(w.to_json(), restored.to_json());
        assert_eq!(restored.loadout.groups().len(), 1);
        for (set, count) in [(1, 3), (2, 1)] {
            restored.weapon_view = set;
            let rs = evaluate_workspace_groups(
                &restored,
                &root,
                "Witch",
                "Infernalist",
                Some(&route.to_json()),
            )
            .unwrap();
            let r = &rs[0];
            assert_eq!(r.group_id, HOUND_GEM);
            assert_eq!(r.count, Some(count));
            assert!(r.parts[0].dps.unwrap() < baseline);
            assert_eq!(r.minion_roster_dps().unwrap().count, count);
        }
        restored.weapon_view = 1;
        let reduced = evaluate_workspace_groups(
            &restored,
            &root,
            "Witch",
            "Infernalist",
            Some(&one.to_json()),
        )
        .unwrap();
        assert!(reduced[0].count.is_none());
        assert!(
            evaluate_workspace_groups(&restored, &root, "Witch", "Infernalist", None)
                .unwrap()
                .is_empty()
        );
        assert_eq!(restored.reservation_count(1, HOUND_GEM), Some(3));
        assert_eq!(restored.loadout.groups()[0].supports().len(), 1);
    }

    #[test]
    fn exact_planned_minion_counts_accept_zero_and_do_not_mix_sets_or_commands() {
        let root = catalog::default_release();
        let data = Catalog::new(&root);
        let mut saved = Workspace::default();
        for (slot, gem) in [(0, BRUTE), (1, MAGE)] {
            saved.place_skill(slot, gem, &data).unwrap();
            saved.set_planned_gem_level(slot, Some(20), &data).unwrap();
        }
        let store = builds::Store::memory().unwrap();
        let original = store
            .create("Roster draft test", "Sorceress", "", false)
            .unwrap();
        assert!(workspace_minion_count(&saved, ActiveWeaponSet::I, &data, BRUTE).is_none());
        saved.record_reservation(1, BRUTE, Some(0), &data).unwrap();
        saved.record_reservation(1, MAGE, Some(3), &data).unwrap();
        saved.record_reservation(2, BRUTE, Some(12), &data).unwrap();
        store.save_workspace(original.id, 0, &saved, &root).unwrap();
        let original_bytes = store.export_backup(original.id).unwrap();
        let fresh = builds::Store::memory().unwrap();
        let imported = fresh.import_backup_at(&original_bytes, &root).unwrap();
        let (_, mut loaded) = fresh.load_workspace(imported.id, &root).unwrap().unwrap();
        assert_eq!(loaded, saved);
        let base = |gem, set| {
            let detail = data.skill_detail(gem).unwrap();
            calc::skill_system::evaluate_group(
                gem,
                Input {
                    detail: &detail,
                    base: 20,
                    equipment: GearContext::from_selected_set(set, &[]),
                    links: Some(&[]),
                    passives: &Default::default(),
                },
            )
            .damage
            .unwrap()
        };
        let brute_i = workspace_minion_count(&loaded, ActiveWeaponSet::I, &data, BRUTE).unwrap();
        let mage_i = workspace_minion_count(&loaded, ActiveWeaponSet::I, &data, MAGE).unwrap();
        assert!(workspace_minion_count(&loaded, ActiveWeaponSet::II, &data, BRUTE).is_none());
        let mut a = base(BRUTE, ActiveWeaponSet::I);
        let mut m = base(MAGE, ActiveWeaponSet::I);
        assert!(a.count.is_none() && m.count.is_none());
        brute_i.attach(&mut m);
        assert!(m.count.is_none());
        let plain_dps = a.parts[0].dps.unwrap();
        brute_i.attach(&mut a);
        mage_i.attach(&mut m);
        assert_eq!((a.count, m.count), (Some(0), Some(3)));
        assert_eq!(a.parts[0].dps, Some(plain_dps));

        loaded.weapon_view = 2;
        assert!(workspace_minion_count(&loaded, ActiveWeaponSet::II, &data, MAGE).is_none());
        let brute_ii = workspace_minion_count(&loaded, ActiveWeaponSet::II, &data, BRUTE).unwrap();
        let mut b = base(BRUTE, ActiveWeaponSet::II);
        brute_ii.attach(&mut b);
        assert_eq!(b.count, Some(12));
        assert_eq!(b.parts[0].dps_kind, Some(DpsKind::PerMinionAction));
        assert_eq!(b.parts[0].dps, Some(plain_dps));
        let mut command = base(BRUTE, ActiveWeaponSet::II);
        command.parts[0].name = "Command".into();
        command.parts[0].dps = None;
        command.parts[0].dps_kind = None;
        brute_ii.attach(&mut command);
        assert!(command.count.is_none());
        let mut proxy = base(BRUTE, ActiveWeaponSet::II);
        proxy.actor = Actor::DemonMagus;
        brute_ii.attach(&mut proxy);
        assert!(proxy.count.is_none());
        assert_eq!(store.export_backup(original.id).unwrap(), original_bytes);
    }
}

/// Catalog timing for the exact saved group. Use an unambiguous modeled rank
/// if present; never substitute a Demon Magus child spell's rank.
pub fn snapshot_action_timing(
    group: &Value,
    reports: &[SkillReport],
    root: &std::path::Path,
) -> Vec<calc::catalog_skill::ActionTiming> {
    let Some(id) = group["id"].as_str() else {
        return Vec::new();
    };
    let ranks: std::collections::BTreeSet<_> = reports
        .iter()
        .filter(|r| r.group_id == id && r.actor != calc::damage::Actor::DemonMagus)
        .map(|r| r.effective_level)
        .collect();
    let level = match ranks.len() {
        0 => group["lv"].as_u64(),
        1 => ranks.first().copied(),
        _ => return Vec::new(),
    };
    let Some(level) = level.filter(|l| (1..=40).contains(l)) else {
        return Vec::new();
    };
    let Some(detail) = builds::drafts::Catalog::new(root).skill_detail(id) else {
        return Vec::new();
    };
    calc::catalog_skill::evaluate(&detail, level)
        .map(|catalog| catalog.actions.iter().filter_map(|a| a.timing()).collect())
        .unwrap_or_default()
}

/// Only verified one-action child spells supply an Energy cost. Their listed
/// base cast times do not incorporate TotalCastTime modifiers or event rates.
pub fn meta_base_energy<'a>(
    parent: &str,
    links: impl IntoIterator<Item = (&'a str, u8)>,
    root: &std::path::Path,
) -> Option<calc::meta_energy::BaseEnergy> {
    use loadout::Resolver;
    let catalog = builds::drafts::Catalog::new(root);
    let parent_spec = catalog.gem(parent)?;
    let parent = catalog.skill_detail(parent)?;
    let mut ids = std::collections::BTreeSet::new();
    let mut times = Vec::new();
    for (id, level) in links {
        if times.len() >= loadout::MAX_LINKS_PER_GROUP
            || !ids.insert(id)
            || catalog.linked_skill_role(&parent_spec, &catalog.gem(id)?, level)
                != Some(loadout::LinkedRole::Triggered)
        {
            return None;
        }
        let detail = catalog.skill_detail(id)?;
        let checked = calc::catalog_skill::evaluate(&detail, u64::from(level)).ok()?;
        let mut actions = checked
            .actions
            .iter()
            .filter(|a| a.has_exact_level && a.is_direct_player_spell());
        let action = actions.next()?;
        if actions.next().is_some() {
            return None;
        }
        times.push(action.listed_cast_ms?);
    }
    calc::meta_energy::base_requirement(&parent, &times)
}

/// Resolve a real nested skill against this catalog before evaluating its
/// selected weapon. This is separate from the self-cast group's reports.
pub fn linked_proxy_hit(
    parent: &str,
    child: &loadout::LinkedSkill,
    gear: calc::skill_system::GearContext<'_>,
    root: &std::path::Path,
) -> Option<Result<SkillReport, &'static str>> {
    use loadout::Resolver;
    let catalog = builds::drafts::Catalog::new(root);
    let parent_spec = catalog.gem(parent)?;
    let child_spec = catalog.gem(&child.gem)?;
    if catalog.linked_skill_role(&parent_spec, &child_spec, child.level)
        != Some(loadout::LinkedRole::Proxy)
    {
        return None;
    }
    calc::damage::ancestral_mace_proxy_hit(
        parent,
        &catalog.skill_detail(parent)?,
        &child.gem,
        u64::from(child.level),
        &catalog.skill_detail(&child.gem)?,
        gear,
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

/// Checked equipment for an explicit stage preview on the planned snapshot,
/// not a captured tooltip or a different weapon set.
pub fn planned_snapshot_skill_equipment(data: &Value) -> Result<Vec<Value>, &'static str> {
    calc::checked_snapshot_equipment(data).map(snapshot_skill_equipment)
}

/// Exact saved support links. Shared by snapshot calculation and rank display;
/// captured/unknown links never turn into verified bonuses.
pub(crate) fn snapshot_support_ids(
    group: &Value,
    id: &str,
    catalog: &builds::drafts::Catalog<'_>,
) -> Option<Vec<String>> {
    let ids = array(&group["links"])
        .iter()
        .filter(|link| !link.is_null())
        .map(|link| link["id"].as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    let slot = loadout::Draft::from_json(
        &serde_json::json!({"schema": 1, "gear": {}, "skills": [{"gem": id, "supports": ids}]}),
        catalog,
    )
    .ok()?;
    slot.validate(catalog).ok()?.is_empty().then_some(ids)
}

fn snapshot_passive_modifiers(
    data: &Value,
    root: &std::path::Path,
) -> Option<calc::skill_modifiers::HitModifiers> {
    if current_source(root) {
        let class = data["character_class"].as_str()?;
        let ascendancy = data["ascendancy"].as_str()?;
        let resolved = catalog::tree_for(root, class, Some(ascendancy)).ok()?;
        let by_id = resolved
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n))
            .collect::<std::collections::BTreeMap<_, _>>();
        // Saved allocations remain authoritative identities, not old effect
        // text. Do not silently drop deleted nodes or guess replacements.
        let mut nodes = Vec::new();
        for row in array(&data["tree"]) {
            let node = by_id.get(row["id"].as_str()?)?;
            let raw: Value = serde_json::from_str(&node.raw).ok()?;
            let stats = array(&raw["stats"])
                .iter()
                .filter_map(Value::as_str)
                .map(crate::game_text::clean_game_text)
                .collect::<Vec<_>>();
            nodes.push((node.id.as_str(), node.name.as_str(), stats));
        }
        return Some(calc::skill_modifiers::HitModifiers::from_allocated(
            nodes
                .iter()
                .map(|(id, name, lines)| (*id, *name, lines.as_slice())),
        ));
    }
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
    Some(calc::skill_modifiers::HitModifiers::from_allocated(
        nodes
            .iter()
            .map(|(id, name, lines)| (id.as_str(), name.as_str(), lines.as_slice())),
    ))
}

/// Rank projection for each verified ordinary planned gem, even when it has
/// no damage part (e.g. a curse). Uses the same checked gear, links and rank
/// engine as skill calculations; never calculates a captured or granted
/// skill's level by copying a related ordinary gem.
pub fn snapshot_group_ranks(
    data: &Value,
    root: &std::path::Path,
) -> std::collections::BTreeMap<String, calc::skill_system::SkillRank> {
    let Ok(items) = planned_snapshot_skill_equipment(data) else {
        return Default::default();
    };
    let equipment = calc::skill_system::GearContext::from_recorded(&items);
    let catalog = builds::drafts::Catalog::new(root);
    let Some(passives) = snapshot_passive_modifiers(data, root) else {
        return Default::default();
    };
    let groups = array(&data["gems"]);
    groups
        .iter()
        .filter_map(|group| {
            let id = group["id"].as_str()?;
            if groups.iter().filter(|g| g["id"] == id).count() != 1
                || matches!(
                    group["origin"].as_str(),
                    Some("item_granted" | "ascendancy")
                )
            {
                return None;
            }
            let base = group["lv"].as_u64().filter(|v| (1..=20).contains(v))?;
            let detail = catalog.skill_detail(id)?;
            if detail["state"] != "released"
                || detail["tier"].as_u64().is_none_or(|t| t == 0)
                || u64::from(catalog.planned_gem_minimum(id)?) > base
            {
                return None;
            }
            let ids = snapshot_support_ids(group, id, &catalog)?;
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
                .map(|(id, name, detail)| calc::skill_resources::Support {
                    id,
                    name,
                    detail: detail.as_ref(),
                })
                .collect::<Vec<_>>();
            let rank = calc::skill_system::rank(&calc::skill_system::Input {
                detail: &detail,
                base,
                equipment,
                links: Some(&links),
                passives: &passives,
            });
            Some((id.into(), rank))
        })
        .collect()
}

/// Player groups consume the same level/link/gear/passive calculator as
/// the draft editor. Non-player actors retain separate reports.
/// An item-granted skill belongs to exactly one verified selected owner and
/// a recorded rank. A Set I weapon-grant rank cannot attest a different Set II
/// weapon, even if it happens to share a base. No unique implicit override is
/// inferred from its base; unknown item-grant origins fail closed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum GrantOwnership {
    NotItemGrant,
    Recorded,
    /// An exact unlabelled legacy trigger can retain an intrinsic reference,
    /// not an equipped skill, active condition source or assumed event rate.
    ReferenceOnlyTriggered,
    Unresolved,
}
pub(crate) fn snapshot_grant_ownership(
    group: &Value,
    root: &std::path::Path,
    equipment: calc::skill_system::GearContext<'_>,
) -> GrantOwnership {
    let Some(id) = group["id"].as_str() else {
        return GrantOwnership::Unresolved;
    };
    let explicit = group["origin"] == "item_granted";
    if !explicit {
        // A normal socketable gem remains itself even if an item can also
        // grant that skill. Legacy unlabelled tier-zero records require proof.
        let Some(detail) = builds::drafts::Catalog::new(root).skill_detail(id) else {
            return GrantOwnership::NotItemGrant;
        };
        if detail["tier"].as_u64().is_some_and(|tier| tier > 0) || group["origin"] == "ascendancy" {
            return GrantOwnership::NotItemGrant;
        }
    }

    let c = builds::drafts::Catalog::new(root);
    let Ok(bases) = catalog::skill_grant_bases(root, id) else {
        return GrantOwnership::Unresolved;
    };
    let mut owners = equipment
        .item_identities()
        .filter(|(_, item)| c.item_grant_ids(item).0.iter().any(|grant| grant == id));
    let Some((slot, owner_id)) = owners.next() else {
        if explicit || !bases.is_empty() {
            return GrantOwnership::Unresolved;
        }
        // A legacy unlabelled tier-zero record may be granted by a unique.
        // An ambiguous label is sufficient to block, never sufficient to own.
        let possible_unique = c
            .gem_label(id, false)
            .is_some_and(|label| catalog::has_unique_grant_label(root, &label).unwrap_or(true));
        if possible_unique {
            // Legacy captures could list the exact triggered child by ID,
            // without an attested item. Preserve only its intrinsic reference.
            // Never promote it to a selected/equipped or repeatable skill.
            let exact_trigger = group["origin"].is_null()
                && group["lv"].as_u64().is_some_and(|rank| {
                    (1..=40).contains(&rank)
                        && c.skill_detail(id).is_some_and(|detail| {
                            calc::catalog_skill::evaluate(&detail, rank).is_ok_and(|r| {
                                !r.actions.is_empty()
                                    && r.actions.iter().all(|a| {
                                        a.has_exact_level
                                            && a.activity
                                                == calc::catalog_skill::Activity::Triggered
                                    })
                            })
                        })
                });
            return if exact_trigger {
                GrantOwnership::ReferenceOnlyTriggered
            } else {
                GrantOwnership::Unresolved
            };
        }
        return GrantOwnership::NotItemGrant;
    };
    let slot_valid = loadout::Slot::ALL
        .into_iter()
        .find(|candidate| candidate.calculation_key() == slot)
        .is_some_and(|candidate| {
            loadout::Resolver::gear(&c, owner_id).is_some_and(|gear| gear.class.fits(candidate))
        });
    if owners.next().is_some()
        || !slot_valid
        || !group["lv"].as_u64().is_some_and(|rank| {
            (1..=40).contains(&rank)
                && c.skill_detail(id).is_some_and(|detail| {
                    calc::catalog_skill::evaluate(&detail, rank)
                        .is_ok_and(|r| r.actions.iter().any(|a| a.has_exact_level))
                })
        })
        || (matches!(slot, "main" | "off")
            && equipment.scope() == calc::skill_system::GearScope::SetII)
    {
        return GrantOwnership::Unresolved;
    }
    GrantOwnership::Recorded
}

fn catalog_groups(
    data: &Value,
    reports: Vec<SkillReport>,
    root: &std::path::Path,
    options: calc::minions::MinionOptions,
) -> Vec<SkillReport> {
    let Ok(items) = calc::checked_snapshot_equipment(data) else {
        return reports
            .into_iter()
            .filter(|r| {
                array(&data["gems"])
                    .iter()
                    .filter(|g| g["id"] == r.group_id)
                    .all(|g| {
                        snapshot_grant_ownership(
                            g,
                            root,
                            calc::skill_system::GearContext::from_recorded(&[]),
                        ) == GrantOwnership::NotItemGrant
                    })
            })
            .collect();
    };
    let equipment = snapshot_skill_equipment(items);
    catalog_groups_projected(
        data,
        reports,
        root,
        options,
        calc::skill_system::GearContext::from_recorded(&equipment),
    )
}

/// Shared projection of the same intrinsic/action and repeatable result into
/// the public native skill report. Both saved workspace and snapshot callers
/// use this rather than silently dropping current-source spell actions.
fn project_group_reports(
    id: &str,
    name: &str,
    detail: &Value,
    result: calc::skill_system::GroupReport,
) -> Vec<SkillReport> {
    use calc::catalog_skill::IntrinsicDamage;
    use calc::damage::DpsKind;
    let source_minion = detail.get("sourceMinionBasic").is_some();
    let coverage = result.coverage();
    let prefers_catalog = result.prefers_catalog();
    let command = result.minion_command;
    let repeatable = result.catalog.repeatable.clone();
    let mut group_reports = if !prefers_catalog {
        result.damage.ok().into_iter().collect::<Vec<_>>()
    } else {
        let checked = result.catalog;
        let mut sources = checked.rank.sources;
        sources.extend(checked.subtotal_sources);
        sources.push(coverage.caption().into());
        let mut by_scope: Vec<SkillReport> = Vec::new();
        for row in checked.parts {
            let (minimum, maximum, note, dps, dps_kind, kind) = match row.amount {
                IntrinsicDamage::Hit { element, low, high } => {
                    if let Some([a, b]) = row.hit_subtotal {
                        (
                            a,
                            b,
                            format!(
                                "Pinned {element:?} hit with verified unconditional modifiers (no assumed Area scope) ({low:.2}–{high:.2} base)."
                            ),
                            None,
                            None,
                            Basis::DraftSubtotal,
                        )
                    } else {
                        (
                            low,
                            high,
                            format!("Pinned {element:?} base hit. No inferred hit rate."),
                            None,
                            None,
                            Basis::BaseReference,
                        )
                    }
                }
                IntrinsicDamage::DamageOverTime {
                    element,
                    per_second,
                } => {
                    let amount = row.dot_subtotal.unwrap_or(per_second);
                    let modeled = row.dot_subtotal.is_some() || row.timed_dot.is_some();
                    (
                        amount,
                        amount,
                        if modeled {
                            format!(
                                "Verified {element:?} damage rate while applied ({per_second:.2} base); no target uptime inferred."
                            )
                        } else {
                            format!(
                                "Pinned intrinsic {element:?} damage over time; no target uptime inferred."
                            )
                        },
                        Some(amount),
                        Some(if modeled {
                            DpsKind::ScopedDamageOverTime
                        } else {
                            DpsKind::BaseDamageOverTime
                        }),
                        if modeled {
                            Basis::DraftSubtotal
                        } else {
                            Basis::BaseReference
                        },
                    )
                }
                IntrinsicDamage::BaseContribution { element, low, high } => (
                    low,
                    high,
                    format!("Pinned {element:?} base contribution, not a complete hit."),
                    None,
                    None,
                    Basis::BaseReference,
                ),
            };
            let part = if row.component == row.action {
                row.action
            } else {
                format!("{} · {}", row.action, row.component)
            };
            let result = PartReport {
                name: part,
                minimum,
                maximum,
                typed_damage: row.typed_damage,
                hit_basis: row.hit_basis,
                average: None,
                dps,
                dps_kind,
                timed_dot: row.timed_dot,
                scheduled_hit: row.scheduled_hit,
                rate: None,
                rate_kind: None,
                mana_per_use: None,
                crit_chance: None,
                crit_bonus: None,
                kind,
                note: Some(note),
            };
            if let Some(existing) = by_scope.iter_mut().find(|r| r.actor == row.scope) {
                existing.parts.push(result);
            } else {
                by_scope.push(SkillReport {
                    minion_defences: None,
                    minion_command: None,
                    group_id: id.into(),
                    name: name.to_owned(),
                    actor: row.scope,
                    effective_level: checked.rank.effective,
                    repeatable: None,
                    count: None,
                    parts: vec![result],
                    sources: sources.clone(),
                });
            }
        }
        by_scope
    };
    if source_minion {
        for report in &mut group_reports {
            if report.actor == calc::damage::Actor::Minion {
                report.name = name.to_owned();
            }
        }
    }
    if let Some(command) = command {
        if let Some(actor) = group_reports
            .iter_mut()
            .find(|r| r.actor == calc::damage::Actor::Minion)
        {
            actor.minion_command = Some(command);
        } else {
            group_reports.push(SkillReport {
                minion_defences: None,
                minion_command: Some(command.clone()),
                group_id: id.into(),
                name: name.into(),
                actor: calc::damage::Actor::Minion,
                effective_level: command.effective_rank,
                repeatable: None,
                count: None,
                parts: Vec::new(),
                sources: vec![
                    "Current exact owned command, independent of automatic hit DPS.".into(),
                ],
            });
        }
    }
    if let Some(player) = group_reports
        .iter_mut()
        .find(|r| r.actor == calc::damage::Actor::Player)
    {
        player.repeatable = repeatable;
    }
    group_reports
}

/// Current snapshots must prove the same allocated class grant as a draft.
fn snapshot_current_hound(
    data: &Value,
    root: &std::path::Path,
    catalog: &builds::drafts::Catalog<'_>,
    equipment: calc::skill_system::GearContext<'_>,
    passives: &calc::skill_modifiers::HitModifiers,
    options: calc::minions::MinionOptions,
) -> Option<SkillReport> {
    use builds::drafts::hound_grant::{HOUND_GEM, HoundGrant, is_hound};
    let class = data["character_class"].as_str()?;
    let ascendancy = data["ascendancy"].as_str()?;
    if class != "Witch" || ascendancy != "Infernalist" {
        return None;
    }
    let tree = catalog::tree_for(root, class, Some(ascendancy)).ok()?;
    let graph = passives::RouteGraph::with_ascendancy(&tree, class, ascendancy).ok()?;
    let route = graph.seed_snapshot(&data["tree"]).ok()?;
    let proof = HoundGrant::checked(&tree, class, ascendancy, &route, catalog)?;
    let mut groups = array(&data["gems"])
        .iter()
        .filter(|g| g["id"].as_str().is_some_and(is_hound));
    let group = groups.next();
    if groups.next().is_some() || group.is_some_and(|g| g["origin"] == "item_granted") {
        return None;
    }
    let detail = catalog.skill_detail(HOUND_GEM)?;
    let character_level = data["level"].as_u64()?;
    let base = calc::minions::infernal_hound_grant_level_for(&detail, character_level)?;
    let ids = match group {
        Some(g) => snapshot_support_ids(g, HOUND_GEM, catalog)?,
        None => Vec::new(),
    };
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
        .map(|(id, name, detail)| calc::skill_resources::Support {
            id,
            name,
            detail: detail.as_ref(),
        })
        .collect::<Vec<_>>();
    let mut report = calc::damage::checked_infernal_hound_basic(
        character_level,
        &calc::skill_system::Input {
            detail: &detail,
            base,
            equipment,
            links: Some(&links),
            passives,
        },
        options,
    )?;
    report.sources.push(format!(
        "Verified snapshot class grant capacity {}; not an active count.",
        proof.capacity()
    ));
    if let Some(count) = group.and_then(|g| g.get("count")).filter(|v| !v.is_null()) {
        let count = count.as_u64().filter(|n| *n <= proof.capacity())?;
        report.count = Some(count);
        report.sources.push(format!(
            "Explicit selected Hound count in this saved snapshot: {count}."
        ));
    }
    Some(report)
}

/// One set's explicitly attested equipment; selected-set projections do not
/// use legacy whole-fixture damage or copy reports from the other set.
pub(crate) fn catalog_groups_projected(
    data: &Value,
    mut reports: Vec<SkillReport>,
    root: &std::path::Path,
    options: calc::minions::MinionOptions,
    equipment: calc::skill_system::GearContext<'_>,
) -> Vec<SkillReport> {
    let catalog = builds::drafts::Catalog::new(root);
    if current_source(root) {
        reports.clear();
    }
    let Some(passives) = snapshot_passive_modifiers(data, root) else {
        return Vec::new();
    };
    let groups = array(&data["gems"]);
    // Legacy actor reports were made before selecting an alternate equipment
    // set. Re-evaluate recorded grants through the same selected-source proof.
    reports.retain(|r| {
        groups
            .iter()
            .filter(|g| g["id"] == r.group_id)
            .all(|g| snapshot_grant_ownership(g, root, equipment) == GrantOwnership::NotItemGrant)
    });
    for group in groups {
        let ownership = snapshot_grant_ownership(group, root, equipment);
        if ownership == GrantOwnership::Unresolved {
            continue;
        }
        let equipment = if ownership == GrantOwnership::Recorded {
            equipment.with_recorded_item_rank()
        } else {
            equipment
        };
        let Some(id) = group["id"].as_str() else {
            continue;
        };
        if current_source(root)
            && (builds::drafts::hound_grant::is_hound(id)
                || builds::drafts::granted_command::is_grant(id, &catalog))
        {
            // The grant is handled separately from ordinary socketable gems.
            continue;
        }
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
        if ownership == GrantOwnership::ReferenceOnlyTriggered {
            // The saved trigger ID and rank prove an exact catalog reference,
            // not an equipped item or supported event. No owner modifiers,
            // supports, passive stats, count or DPS are applied.
            let result = calc::skill_system::evaluate_group(
                id,
                calc::skill_system::Input {
                    detail: &detail,
                    base: level,
                    equipment: calc::skill_system::GearContext::from_recorded(&[]),
                    links: Some(&[]),
                    passives: &Default::default(),
                },
            );
            let mut reference = project_group_reports(id, &name, &detail, result);
            reference.retain(|r| r.actor == calc::damage::Actor::TriggeredAction);
            for r in &mut reference {
                r.sources.clear();
                r.sources.push("Exact legacy triggered-action catalog reference; granting item not verified in the selected equipment set. No gear, supports, passives, activation or DPS assumed.".into());
                r.repeatable = None;
                r.count = None;
                r.minion_command = None;
                r.minion_defences = None;
                for p in &mut r.parts {
                    p.kind = calc::damage::Basis::BaseReference;
                    p.dps = None;
                    p.dps_kind = None;
                    p.rate = None;
                    p.rate_kind = None;
                    p.timed_dot = None;
                    p.scheduled_hit = None;
                    p.hit_basis = None;
                    p.average = None;
                    p.mana_per_use = None;
                    p.crit_chance = None;
                    p.crit_bonus = None;
                    p.note = Some("Intrinsic reference only; triggering item not verified.".into());
                }
            }
            reports.extend(reference);
            continue;
        }
        let verified_links = snapshot_support_ids(group, id, &catalog);
        let exact = verified_links
            .as_ref()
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
        let result = calc::skill_system::evaluate_group_with_options(
            id,
            calc::skill_system::Input {
                detail: &detail,
                base: level,
                equipment,
                links: verified_links.is_some().then_some(&links),
                passives: &passives,
            },
            options,
        );
        let mut group_reports = project_group_reports(id, &name, &detail, result);
        if let Some(count) = group["count"].as_u64() {
            for report in &mut group_reports {
                if report.actor == calc::damage::Actor::Minion
                    && report.parts.len() == 1
                    && report.parts[0].dps_kind == Some(calc::damage::DpsKind::PerMinionAction)
                {
                    report.count = Some(count);
                    report.sources.push(format!(
                        "Explicit selected minion count in this saved snapshot: {count}."
                    ));
                }
            }
        }
        if verified_links.is_none() && !array(&group["links"]).is_empty() {
            for report in &mut group_reports {
                report
                    .sources
                    .push("Unverified support links are excluded from this calculation.".into());
            }
        }
        reports.extend(group_reports);
    }
    if current_source(root)
        && let Some(hound) =
            snapshot_current_hound(data, root, &catalog, equipment, &passives, options)
    {
        reports.push(hound);
    }
    if current_source(root)
        && let Some(commands) =
            snapshot_granted_commands(data, root, &catalog, equipment, &passives, options)
    {
        reports.extend(commands);
    }
    reports
}

#[cfg(test)]
#[test]
#[ignore = "requires independently activated current v17 source"]
fn current_fixed_companion_hits_are_separate_and_animation_rate_unknown() {
    use calc::damage::Actor;
    use calc::skill_system::{GearContext, Input, evaluate_group};
    let root = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
    catalog::verify_rule_catalog(&root).unwrap();
    let c = builds::drafts::Catalog::new(&root);
    let id = "Metadata/Items/Gems/SkillGemMistRaven";
    let detail = c.skill_detail(id).unwrap();
    let passives = Default::default();
    let base = evaluate_group(
        id,
        Input {
            detail: &detail,
            base: 20,
            equipment: GearContext::from_recorded(&[]),
            links: Some(&[]),
            passives: &passives,
        },
    );
    let hit = base.damage.as_ref().unwrap();
    assert_eq!(hit.actor, Actor::Minion);
    assert_eq!(hit.parts.len(), 1);
    let basic = &hit.parts[0];
    assert_eq!([basic.minimum, basic.maximum], [732., 1101.]);
    assert!(
        basic.rate.is_none()
            && basic.dps.is_none()
            && hit.count.is_none()
            && hit.minion_defences.is_none()
    );
    let command = base.minion_command.as_ref().unwrap();
    assert_eq!(command.actor_id, "MistRavenCompanion");
    assert_eq!(command.action_id, "MistRavenCommandDiveBomb");
    assert_eq!(command.parts[0].hit_range, [2440., 3670.]);
    assert_eq!(command.parts[0].typed_base["chaos"], [1708., 2569.]);
    assert_eq!(command.child_action_ms, None);
    assert_eq!(command.child_cooldown_ms, Some(12000.));
    assert_eq!(command.base_mana, Some(8.));
    assert_eq!(command.mana_after_links, Some(8.));
    assert!(
        command
            .actor_effects
            .iter()
            .any(|s| s.contains("Undamageable"))
    );
    let support = "Metadata/Items/Gem/SupportGemFeedingFrenzyTwo";
    let choices = catalog::named(&root, catalog::Module::Supports, "Feeding Frenzy II").unwrap();
    let exact = choices
        .iter()
        .find(|r| r.id == support)
        .or_else(|| {
            if choices.len() == 1 {
                choices.first()
            } else {
                None
            }
        })
        .unwrap();
    let support_detail = c.support_detail(&exact.id).unwrap();
    let l = [calc::skill_resources::Support {
        id: &exact.id,
        name: &exact.name,
        detail: Some(&support_detail),
    }];
    let linked = evaluate_group(
        id,
        Input {
            detail: &detail,
            base: 20,
            equipment: GearContext::from_recorded(&[]),
            links: Some(&l),
            passives: &passives,
        },
    );
    let basic = &linked.damage.as_ref().unwrap().parts[0];
    let command = linked.minion_command.as_ref().unwrap();
    assert!((basic.minimum - 988.2).abs() < 1e-6);
    assert!((command.parts[0].scoped_hit.as_ref().unwrap().hit_range[0] - 3294.).abs() < 1e-6);
    assert!(basic.dps.is_none() && command.child_action_ms.is_none());
    let mut forged = detail.clone();
    forged["sourceMinionWeaponCommand"]["actionMs"] = serde_json::json!(1000);
    assert!(calc::minion_commands::current_command(&forged, 20).is_none());
}

#[cfg(test)]
#[test]
fn sniper_command_uses_the_minions_exact_rank_not_the_players_wrapper_damage() {
    use calc::{damage::Actor, minion_commands::base_impact};
    use serde_json::json;
    let root = catalog::default_release();
    let catalog = builds::drafts::Catalog::new(&root);
    let id = "Metadata/Items/Gems/SkillGemSkeletalSniper";
    let detail = catalog.skill_detail(id).unwrap();
    let projected = base_impact(id, &detail, 20).unwrap();
    assert_eq!(
        (
            projected.minion_id.as_str(),
            projected.command_id.as_str(),
            projected.action_id.as_str()
        ),
        (
            "RaisedSkeletonSniper",
            "CommandSkeletalSniperPlayer",
            "GasShotSkeletonSniperMinion"
        )
    );
    assert_eq!(projected.command_base_mana, 85.0);
    assert_eq!(projected.hit.actor, Actor::Minion);
    assert!(projected.hit.count.is_none());
    let [impact] = projected.hit.parts.as_slice() else {
        panic!("Expected only landed arrow impact")
    };
    assert!((impact.minimum - 131.2).abs() < 1e-8 && (impact.maximum - 243.2).abs() < 1e-8);
    assert!(
        impact.dps.is_none()
            && impact.rate.is_none()
            && impact.crit_chance.is_none()
            && impact.mana_per_use.is_none()
    );
    let generic = calc::skill_system::evaluate_group_with_options(
        id,
        calc::skill_system::Input {
            detail: &detail,
            base: 20,
            equipment: calc::skill_system::GearContext::from_recorded(&[]),
            links: Some(&[]),
            passives: &Default::default(),
        },
        Default::default(),
    );
    assert!(
        generic
            .damage
            .unwrap()
            .parts
            .iter()
            .all(|p| !p.name.contains("Gas Arrow"))
    );
    assert!(base_impact(id, &detail, 0).is_none());
    assert!(base_impact(id, &detail, 41).is_none());
    let mut current = detail.clone();
    current["sourceRequirements"] = json!({});
    assert!(
        base_impact(id, &current, 20).is_none(),
        "historical command curve must not masquerade as current"
    );
    assert!(base_impact("Metadata/Items/Gems/SkillGemSkeletalBrute", &detail, 20).is_none());
    let mut wrong = detail.clone();
    wrong["effects"][1]["id"] = json!("CommandSkeletalBrutesPlayer");
    assert!(base_impact(id, &wrong, 20).is_none());
    wrong = detail.clone();
    wrong["effects"][1]["levels"]
        .as_object_mut()
        .unwrap()
        .remove("20");
    assert!(base_impact(id, &wrong, 20).is_none());
}

#[cfg(test)]
#[test]
fn brute_command_uses_exact_frozen_explosion_separate_from_wrappers_and_basic_attacks() {
    use calc::{
        damage::{Actor, Basis},
        minion_commands::base_impact,
        skill_modifiers::DamageType,
    };
    let root = catalog::default_release();
    let catalog = builds::drafts::Catalog::new(&root);
    let id = "Metadata/Items/Gems/SkillGemSkeletalBrute";
    let detail = catalog.skill_detail(id).unwrap();
    let projected = base_impact(id, &detail, 20).unwrap();
    assert_eq!(projected.minion_id, "RaisedSkeletonBrute");
    assert_eq!(projected.command_id, "CommandSkeletalBrutesPlayer");
    assert_eq!(projected.action_id, "ShatteringRoarSkeletalBruteMinion");
    assert_eq!(projected.command_base_mana, 83.);
    assert_eq!(projected.command_action_ms, 1000.);
    assert_eq!(projected.child_action_ms, Some(1000.));
    assert_eq!(projected.child_cooldown_ms, Some(3000.));
    assert_eq!(projected.child_stored_uses, Some(1));
    assert_eq!(projected.hit.actor, Actor::Minion);
    assert_eq!(projected.hit.count, None);
    assert_eq!(projected.hit.repeatable, None);
    let [hit] = projected.hit.parts.as_slice() else {
        panic!("one frozen explosion")
    };
    assert_eq!(hit.kind, Basis::BaseReference);
    assert_eq!(hit.typed_damage[0].kind, DamageType::Cold);
    assert_eq!([hit.minimum, hit.maximum], [7983., 11974.]);
    assert!(hit.dps.is_none() && hit.rate.is_none() && hit.mana_per_use.is_none());
    assert!(
        projected
            .condition
            .contains("consuming Freeze on one frozen target")
    );
    for rank in [1, 20, 40] {
        assert!(base_impact(id, &detail, rank).is_some());
    }
    assert!(base_impact(id, &detail, 0).is_none());
    assert!(base_impact(id, &detail, 41).is_none());
    let mut invalid = detail.clone();
    invalid["effects"][1]["id"] = serde_json::json!("CommandSkeletalSniperPlayer");
    assert!(base_impact(id, &invalid, 20).is_none());
    let basic = calc::damage::base_reference(id, 20).unwrap();
    assert!(
        basic
            .parts
            .iter()
            .all(|p| !p.name.contains("Shattering Roar"))
    );
}

#[cfg(test)]
#[test]
fn arcane_wave_is_an_observed_secondary_not_a_buff_or_passive_hit() {
    use calc::secondary_trigger::{ARCANE_PARRY, TriggerObservation as Event, observed_hit};
    let root = catalog::default_release();
    let catalog = builds::drafts::Catalog::new(&root);
    let detail = catalog.skill_detail(ARCANE_PARRY).unwrap();
    let calculate = |event| observed_hit(ARCANE_PARRY, &detail, 20, event);
    assert!(calculate(Event::NotObserved).is_none());
    let wave = calculate(Event::SuccessfulFullyImbuedParry).unwrap();
    assert_eq!(wave.actor, calc::damage::Actor::TriggeredAction);
    assert_eq!(wave.parts.len(), 1);
    let hit = &wave.parts[0];
    assert_eq!([hit.minimum, hit.maximum], [94.0, 141.0]);
    assert!(hit.dps.is_none() && hit.rate.is_none() && hit.crit_chance.is_none());
    let report = calc::skill_system::evaluate(calc::skill_system::Input {
        detail: &detail,
        base: 20,
        equipment: calc::skill_system::GearContext::from_recorded(&[]),
        links: Some(&[]),
        passives: &Default::default(),
    });
    assert!(
        report.parts.is_empty(),
        "Parent/non-event cannot report the triggered hit."
    );
    let mut invalid = detail.clone();
    invalid["effects"][1]["id"] = serde_json::json!("AnotherAction");
    assert!(
        observed_hit(
            ARCANE_PARRY,
            &invalid,
            20,
            Event::SuccessfulFullyImbuedParry
        )
        .is_none()
    );
    let mut conflicting = detail.clone();
    conflicting["effects"][1]["levels"]["20"]["effects"][0]["lines"][0] =
        serde_json::json!("1000 to 2000 base Physical Damage");
    assert!(
        observed_hit(
            ARCANE_PARRY,
            &conflicting,
            20,
            Event::SuccessfulFullyImbuedParry
        )
        .is_none()
    );
    assert!(observed_hit(ARCANE_PARRY, &detail, 41, Event::SuccessfulFullyImbuedParry).is_none());
}

#[cfg(test)]
#[test]
fn pinned_mace_proxy_hit_is_distinct_from_the_wearers_attack() {
    use calc::damage::Actor;
    use calc::skill_system::{ActiveWeaponSet, GearContext};
    use serde_json::json;
    let root = catalog::default_release();
    let parent = "Metadata/Items/Gems/SkillGemAncestralWarriorTotem";
    let sunder = loadout::LinkedSkill {
        gem: "Metadata/Items/Gems/SkillGemSunder".into(),
        level: 20,
    };
    let weapon = json!({"slot":"main","category":"Two Hand Maces","catalog_base_units":true,
        "properties":{"physical_damage_min":100,"physical_damage_max":200}, "craft_exact":true,
        "craft_stats":[["attack_damage_+%",900],["attack_skill_gem_level_+",5]]});
    let gear = [weapon.clone()];
    let hit = linked_proxy_hit(
        parent,
        &sunder,
        GearContext::from_selected_set(ActiveWeaponSet::I, &gear),
        &root,
    )
    .unwrap()
    .unwrap();
    assert_eq!(hit.actor, Actor::ProxyAction);
    assert_eq!(hit.effective_level, 20);
    assert!(hit.count.is_none());
    assert_eq!(
        hit.parts
            .iter()
            .map(|p| [p.minimum, p.maximum])
            .collect::<Vec<_>>(),
        [[653., 1306.], [265., 530.]]
    );
    assert!(
        hit.parts
            .iter()
            .all(|p| p.dps.is_none() && p.rate.is_none() && p.mana_per_use.is_none())
    );
    let mut invalid = weapon.clone();
    invalid["category"] = json!("Two Hand Swords");
    for rows in [
        vec![],
        vec![invalid],
        vec![weapon, json!({"slot":"off","category":"One Hand Maces"})],
    ] {
        assert!(
            linked_proxy_hit(
                parent,
                &sunder,
                GearContext::from_selected_set(ActiveWeaponSet::II, &rows),
                &root
            )
            .unwrap()
            .is_err()
        );
    }
    let ice_shot = loadout::LinkedSkill {
        gem: "Metadata/Items/Gem/SkillGemIceShot".into(),
        level: 20,
    };
    assert_eq!(
        linked_proxy_hit(parent, &ice_shot, GearContext::from_recorded(&gear), &root)
            .unwrap()
            .unwrap_err(),
        "No checked mace-only weapon hit curve for this linked skill."
    );
    for id in [
        "Metadata/Items/Gem/SkillGemHammerOfTheGods",
        "Metadata/Items/Gem/SkillGemFireball",
    ] {
        let child = loadout::LinkedSkill {
            gem: id.into(),
            level: 20,
        };
        assert!(
            linked_proxy_hit(parent, &child, GearContext::from_recorded(&gear), &root).is_none()
        );
    }
}

#[cfg(test)]
mod shared_calculation_tests {
    use super::*;
    use calc::damage::Actor;
    use serde_json::json;

    #[test]
    fn exact_meta_energy_uses_saved_child_ids_and_native_cast_times() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let parent = "Metadata/Items/Gems/SkillGemCastOnCritical";
        let child = "Metadata/Items/Gem/SkillGemFireball";
        let one = meta_base_energy(parent, [(child, 20)], &root).unwrap();
        assert_eq!(one.energy, 120.);
        assert!(one.automatic_at_threshold);
        assert!(meta_base_energy(parent, [(child, 20), (child, 20)], &root).is_none());
        assert!(meta_base_energy(parent, [(child, 1)], &root).is_none());
    }

    #[test]
    fn exact_action_timing_keeps_cooldowns_and_commands_separate_without_a_rate() {
        use calc::catalog_skill::Activity;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let frost = snapshot_action_timing(
            &json!({"id":"Metadata/Items/Gems/SkillGemFrostBomb","lv":20}),
            &[],
            &root,
        );
        assert_eq!(frost.len(), 1);
        assert_eq!(frost[0].action_id, "FrostBombPlayer");
        assert_eq!(frost[0].listed_action_ms, Some(800.));
        assert_eq!(frost[0].cooldown_ms, Some(6000.));
        assert_eq!(frost[0].stored_uses, Some(1));
        let sniper = snapshot_action_timing(
            &json!({"id":"Metadata/Items/Gems/SkillGemSkeletalSniper","lv":20}),
            &[],
            &root,
        );
        assert_eq!(sniper.len(), 1);
        assert_eq!(sniper[0].activity, Activity::MinionCommand);
        assert_eq!(sniper[0].listed_action_ms, Some(1250.));
        assert!(sniper[0].cooldown_ms.is_none());
        assert!(
            snapshot_action_timing(
                &json!({"id":"Metadata/Items/Gems/SkillGemFrostBomb","lv":0}),
                &[],
                &root
            )
            .is_empty()
        );
    }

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
                equipment: calc::skill_system::GearContext::from_recorded(&gear),
                links: Some(&[]),
                passives: &passive,
            },
        )
        .damage
        .unwrap();
        let result = catalog_groups(&snapshot, vec![], &root, Default::default());
        let lookup = &result;
        assert_eq!(lookup.len(), 1);
        assert_eq!(lookup[0].effective_level, 17); // Verified +4 wand and +3 amulet.
        assert_eq!(lookup[0].effective_level, shared.effective_level);
        assert_eq!(lookup[0].parts[0].dps, shared.parts[0].dps);
        assert!(lookup[0].parts[0].dps.unwrap() > 0.0);
        assert_eq!(lookup[0].group_id, id);
        let cold = "Metadata/Items/Gems/SupportGemColdInfusion";
        snapshot["gems"][0]["links"] = json!([{"id": cold}]);
        let linked = catalog_groups(&snapshot, vec![], &root, Default::default());
        assert!(linked[0].parts[0].dps.unwrap() > lookup[0].parts[0].dps.unwrap());
        snapshot["gems"][0]["links"] = json!([{"id":cold},{"id":cold}]);
        let illegal = catalog_groups(&snapshot, vec![], &root, Default::default());
        assert_eq!(illegal[0].parts[0].minimum, lookup[0].parts[0].minimum);
        assert!(illegal[0].parts[0].dps.is_none());
        assert!(illegal[0].parts[0].rate.is_none());
        snapshot["gems"][0]["links"] = json!([]);
        snapshot["tree"] = json!([]);
        let no_passive = catalog_groups(&snapshot, vec![], &root, Default::default());
        assert!(no_passive[0].parts[0].dps.unwrap() < lookup[0].parts[0].dps.unwrap());
        snapshot["items"][0]["stats"][0][1] = json!(999);
        assert!(catalog_groups(&snapshot, vec![], &root, Default::default()).is_empty());
    }
    #[test]
    fn exact_scheduled_sources_match_in_draft_and_snapshot_without_cast_rate() {
        let root = catalog::default_release();
        let data = builds::drafts::Catalog::new(&root);
        let mut snapshot = calc::planned();
        snapshot["tree"] = json!([]);
        let gear = snapshot_skill_equipment(calc::checked_snapshot_equipment(&snapshot).unwrap());
        for (name, id, period, cast, mean) in [
            (
                "Orb of Storms",
                "Metadata/Items/Gems/SkillGemOrbOfStorms",
                4.,
                0.8,
                150.7,
            ),
            (
                "Ball Lightning",
                "Metadata/Items/Gems/SkillGemBallLightning",
                0.2,
                1.,
                68.125,
            ),
        ] {
            let detail = data.skill_detail(id).unwrap();
            let passives = Default::default();
            let check = |detail, equip, links| {
                calc::skill_system::evaluate_group(
                    id,
                    calc::skill_system::Input {
                        detail,
                        base: 20,
                        equipment: calc::skill_system::GearContext::from_recorded(equip),
                        links,
                        passives: &passives,
                    },
                )
            };
            let baseline = check(&detail, &[], Some(&[]));
            assert!(baseline.catalog.repeatable.is_none());
            let rows = baseline
                .catalog
                .parts
                .iter()
                .filter_map(|p| p.scheduled_hit)
                .collect::<Vec<_>>();
            let [value] = rows.as_slice() else {
                panic!("{name}: {rows:?}")
            };
            assert_eq!(value.period_seconds, period);
            assert_eq!(value.base_creation_seconds, cast);
            assert_eq!(
                value.limits,
                (name == "Orb of Storms").then_some(calc::scheduled_hit::SourceLimits {
                    base_lifetime_ms: 12000,
                    max_sources: 1,
                    total_bolts: 6,
                })
            );

            assert!((value.mean_hit - mean).abs() < 1e-8);
            assert_eq!(value.damage_per_second_in_contact(false), None);
            assert!(
                (value.damage_per_second_in_contact(true).unwrap() - mean / period).abs() < 1e-8
            );

            let mut disqualifier = detail.clone();
            disqualifier["effects"][0]["levels"]["20"]["cooldown"] = json!(2000);
            let mut changed_bounds = detail.clone();
            changed_bounds["effects"][0]["levels"]["20"]["effects"][0]["lines"] =
                json!(["Deals 1 to 3 Lightning Damage"]);
            for candidate in [&disqualifier, &changed_bounds] {
                assert!(
                    check(candidate, &[], Some(&[]))
                        .catalog
                        .parts
                        .iter()
                        .all(|p| p.scheduled_hit.is_none())
                );
            }
            assert!(
                check(&detail, &[], None)
                    .catalog
                    .parts
                    .iter()
                    .all(|p| p.scheduled_hit.is_none())
            );
            let shared = check(&detail, &gear, Some(&[]))
                .catalog
                .parts
                .iter()
                .find_map(|p| p.scheduled_hit)
                .unwrap();
            snapshot["gems"] = json!([{"id":id,"name":name,"lv":20,"links":[]}]);
            let rows = evaluate_snapshot_groups(&snapshot, &root, Default::default());
            assert_eq!(
                rows.iter()
                    .filter(|r| r.group_id == id)
                    .flat_map(|r| &r.parts)
                    .filter_map(|p| p.scheduled_hit)
                    .collect::<Vec<_>>(),
                [shared]
            );
        }
    }

    #[test]
    fn timed_direct_effects_use_actual_pinned_rank_and_scope_in_both_adapters() {
        let root = catalog::default_release();
        let data = builds::drafts::Catalog::new(&root);
        let mut snapshot = calc::planned();
        snapshot["tree"] = json!([]);
        let gear = snapshot_skill_equipment(calc::checked_snapshot_equipment(&snapshot).unwrap());
        for (id, name, effect, dps, secs) in [
            (
                "Metadata/Items/Gems/SkillGemEssenceDrain",
                "Essence Drain",
                "EssenceDrainPlayer",
                454.8,
                4.,
            ),
            (
                "Metadata/Items/Gems/SkillGemContagion",
                "Contagion",
                "ContagionPlayer",
                93.9,
                5.,
            ),
            (
                "Metadata/Items/Gems/SkillGemSoulrend",
                "Soulrend",
                "SoulrendPlayer",
                101.1,
                0.8,
            ),
            (
                "Metadata/Items/Gem/SkillGemProfaneRitual",
                "Profane Ritual",
                "ProfaneRitualPlayer",
                652.2,
                2.,
            ),
        ] {
            let detail = data.skill_detail(id).unwrap();
            let passives = Default::default();
            let check = |items| {
                calc::skill_system::evaluate_group(
                    id,
                    calc::skill_system::Input {
                        detail: &detail,
                        base: 20,
                        equipment: calc::skill_system::GearContext::from_recorded(items),
                        links: Some(&[]),
                        passives: &passives,
                    },
                )
            };
            let baseline = check(&[])
                .catalog
                .parts
                .into_iter()
                .filter_map(|p| p.timed_dot)
                .collect::<Vec<_>>();
            let [baseline] = baseline.as_slice() else {
                panic!("{name}: {baseline:?}");
            };
            assert_eq!(baseline.action_id, effect);
            assert!((baseline.damage_per_second - dps).abs() < 1e-8);
            assert!((baseline.modeled_seconds - secs).abs() < 1e-8);
            assert!((baseline.damage_per_application - dps * secs).abs() < 1e-8);
            snapshot["gems"] = json!([{"id":id,"name":name,"lv":20,"links":[]}]);
            let (draft, reports) = if effect == "SoulrendPlayer" {
                // Soulrend is exclusively granted by Rending Staff. The old
                // fixture evaluated it against the unrelated planned wand/sceptre.
                // Keep the rejection test and prove the same exact action on its
                // real owner, with recorded rank rather than ordinary gem boosts.
                assert!(
                    evaluate_snapshot_groups(&snapshot, &root, Default::default())
                        .iter()
                        .all(|r| r.group_id != id)
                );
                let base = "Metadata/Items/Weapons/TwoHandWeapons/Staves/FourStaff7";
                assert_eq!(
                    catalog::skill_grant_bases(&root, id).unwrap(),
                    [base.to_owned()]
                );
                let staff = [data.gear_record(loadout::Slot::MainHand, base).unwrap()];
                let selected = calc::skill_system::GearContext::from_recorded(&staff);
                let direct = calc::skill_system::evaluate_group(
                    id,
                    calc::skill_system::Input {
                        detail: &detail,
                        base: 20,
                        equipment: selected.with_recorded_item_rank(),
                        links: Some(&[]),
                        passives: &Default::default(),
                    },
                )
                .catalog
                .parts
                .into_iter()
                .find_map(|p| p.timed_dot)
                .unwrap();
                (
                    direct,
                    catalog_groups_projected(
                        &snapshot,
                        vec![],
                        &root,
                        Default::default(),
                        selected,
                    ),
                )
            } else {
                (
                    check(&gear)
                        .catalog
                        .parts
                        .into_iter()
                        .find_map(|p| p.timed_dot)
                        .unwrap(),
                    evaluate_snapshot_groups(&snapshot, &root, Default::default()),
                )
            };
            let saved = reports
                .iter()
                .filter(|r| r.group_id == id)
                .flat_map(|r| &r.parts)
                .filter_map(|p| p.timed_dot)
                .collect::<Vec<_>>();
            assert_eq!(saved, [draft], "{name}");
        }
    }

    #[test]
    fn exact_uninfused_first_hits_match_snapshot_without_adding_alternates() {
        let root = catalog::default_release();
        let data = builds::drafts::Catalog::new(&root);
        let mut snapshot = calc::planned();
        snapshot["tree"] = json!([]);
        let gear = snapshot_skill_equipment(calc::checked_snapshot_equipment(&snapshot).unwrap());
        for (name, id, dps, set) in [
            (
                "Arc",
                "Metadata/Items/Gems/SkillGemArc",
                305.20,
                "ArcPlayer",
            ),
            (
                "Ice Nova",
                "Metadata/Items/Gems/SkillGemIceNova",
                183.12,
                "IceNovaPlayer",
            ),
            (
                "Fireball",
                "Metadata/Items/Gem/SkillGemFireball",
                296.4791666666667,
                "Projectile",
            ),
        ] {
            let detail = data.skill_detail(id).unwrap();
            let passives = Default::default();
            let run = |detail, equipment, links| {
                calc::skill_system::evaluate_group(
                    id,
                    calc::skill_system::Input {
                        detail,
                        base: 20,
                        equipment: calc::skill_system::GearContext::from_recorded(equipment),
                        links,
                        passives: &passives,
                    },
                )
            };
            let baseline = run(&detail, &[], Some(&[])).catalog.repeatable.unwrap();
            assert!((baseline.dps - dps).abs() < 1e-8, "{name}: {baseline:?}");
            assert!(baseline.scope.unwrap().starts_with("Uninfused"));
            let mut absent = detail.clone();
            absent["effects"][0]["levels"]["20"]["effects"]
                .as_array_mut()
                .unwrap()
                .retain(|part| part["set"] != set);
            assert!(run(&absent, &[], Some(&[])).catalog.repeatable.is_none());
            let mut cooldown = detail.clone();
            cooldown["effects"][0]["levels"]["20"]["cooldown"] = json!(1000);
            assert!(run(&cooldown, &[], Some(&[])).catalog.repeatable.is_none());
            assert!(run(&detail, &[], None).catalog.repeatable.is_none());

            snapshot["gems"] = json!([{"id":id,"name":name,"lv":20,"links":[]}]);
            let rows = evaluate_snapshot_groups(&snapshot, &root, Default::default());
            let row = rows.iter().find(|r| r.group_id == id).unwrap();
            let draft = run(&detail, &gear, Some(&[])).catalog.repeatable;
            assert_eq!(row.repeatable, draft);
            assert!(
                row.parts
                    .iter()
                    .all(|p| p.dps_kind.is_none() && p.dps.is_none())
            );
        }
    }

    #[test]
    fn repeatable_projection_survives_snapshot_adapter_and_keeps_alternate_hit_inert() {
        let root = catalog::default_release();
        let data = builds::drafts::Catalog::new(&root);
        let id = "Metadata/Items/Gems/SkillGemComet";
        let detail = data.skill_detail(id).unwrap();
        let mut snapshot = calc::planned();
        snapshot["gems"] = json!([{"id":id,"name":"Comet","lv":20,"links":[]}]);
        snapshot["tree"] = json!([]);
        let gear = snapshot_skill_equipment(calc::checked_snapshot_equipment(&snapshot).unwrap());
        let draft_shaped = calc::skill_system::evaluate_group(
            id,
            calc::skill_system::Input {
                detail: &detail,
                base: 20,
                equipment: calc::skill_system::GearContext::from_recorded(&gear),
                links: Some(&[]),
                passives: &Default::default(),
            },
        );
        let result = evaluate_snapshot_groups(&snapshot, &root, Default::default());
        let report = result.iter().find(|r| r.group_id == id).unwrap();
        assert_eq!(report.repeatable, draft_shaped.catalog.repeatable);
        let rate = report.repeatable.as_ref().unwrap();
        assert_eq!(rate.action_id, "CometPlayer");
        assert!(rate.dps > 0.);
        assert!(report.parts.len() > 1);
        assert!(
            report
                .parts
                .iter()
                .all(|p| p.dps_kind.is_none() && p.dps.is_none())
        );
        assert!(result.iter().filter(|r| r.repeatable.is_some()).count() == 1);
    }

    #[test]
    fn pinned_madness_in_bones_adds_chaos_in_snapshot_shared_spell_without_minion_leak() {
        use calc::skill_modifiers::DamageType;
        let root = catalog::default_release();
        let tree = catalog::tree_for(&root, "Witch", Some("Infernalist")).unwrap();
        let node = tree.nodes.iter().find(|n| n.id == "23738").unwrap();
        let raw: Value = serde_json::from_str(&node.raw).unwrap();
        let lines: Vec<String> = raw["stats"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| crate::game_text::clean_game_text(l.as_str().unwrap()))
            .collect();
        assert_eq!(lines, ["Gain 8% of Physical Damage as extra Chaos Damage"]);
        let mut model = calc::planned();
        let before = evaluate_snapshot_groups(&model, &root, Default::default());
        let index = "Metadata/Items/Gem/SkillGemEntangle";
        let spell = |rows: &[SkillReport]| {
            rows.iter().find(|r| r.group_id == index).unwrap().parts[0].minimum
        };
        model["tree"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":node.id,"name":node.name,"stats":lines}));
        let after = evaluate_snapshot_groups(&model, &root, Default::default());
        let result = after.iter().find(|r| r.group_id == index).unwrap();
        let chaos = result.parts[0]
            .typed_damage
            .iter()
            .find(|d| d.kind == DamageType::Chaos)
            .unwrap();
        assert!(chaos.bounds[0] > 0.);
        assert_eq!(result.parts[0].minimum - spell(&before), chaos.bounds[0]);
        assert_eq!(spell(&after), calc::evaluate(&model).unwrap().low);
        let minions = |rows: &[SkillReport]| {
            rows.iter()
                .filter(|r| r.actor == calc::damage::Actor::Minion)
                .map(|r| (r.group_id.clone(), r.parts[0].minimum, r.parts[0].maximum))
                .collect::<Vec<_>>()
        };
        assert_eq!(minions(&before), minions(&after));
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
                    equipment: calc::skill_system::GearContext::from_recorded(&[]),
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
                    equipment: calc::skill_system::GearContext::from_recorded(&items),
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
                    equipment: calc::skill_system::GearContext::from_recorded(&[]),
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
    #[test]
    fn native_basic_minions_use_checked_modifiers_without_roster_or_actor_leakage() {
        use calc::{
            skill_modifiers::HitModifiers,
            skill_resources::Support,
            skill_system::{Input, evaluate_group_with_options},
        };
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let catalog = builds::drafts::Catalog::new(&root);
        let gear = [
            json!({"slot":"main","name":"Checked sceptre","catalog_base_units":true,
            "craft_exact":true, "craft_stats":[["minion_skill_gem_level_+",3],
                ["minion_damage_+%",25], ["spell_damage_+%",999],
                ["minion_damage_+%_if_enemy_hit_recently",80]]}),
        ];
        let passives = HitModifiers::from_passives(&[(
            "Verified allocation".into(),
            vec!["Minions deal 20% increased Damage".into()],
        )]);
        let id = "Metadata/Items/Gems/SkillGemSkeletalBrute";
        let support = "Metadata/Items/Gems/SupportGemFeedingFrenzy";
        let detail = catalog.skill_detail(id).unwrap();
        let support_detail = catalog.support_detail(support).unwrap();
        let links = [Support {
            id: support,
            name: "Feeding Frenzy I",
            detail: Some(&support_detail),
        }];
        let compute = |equipment, links, recent| {
            evaluate_group_with_options(
                id,
                Input {
                    detail: &detail,
                    base: 20,
                    equipment: calc::skill_system::GearContext::from_recorded(equipment),
                    links: Some(links),
                    passives: &passives,
                },
                calc::minions::MinionOptions {
                    recent_player_hit: recent,
                    minions_in_presence: false,
                    recent_damaging_skills: None,
                    command_ally: None,
                    minion_base_rage: None,
                    ice_armour_recipient_hit: None,
                    character_attributes: None,
                },
            )
            .damage
            .unwrap()
        };
        let base = compute(&[], &[], false);
        let enhanced = compute(&gear, &links, false);
        assert_eq!(enhanced.actor, Actor::Minion);
        assert!(enhanced.count.is_none());
        assert_eq!(enhanced.effective_level, 23);
        assert!(enhanced.parts[0].minimum > base.parts[0].minimum);
        assert!(enhanced.parts[0].dps.unwrap() > base.parts[0].dps.unwrap());
        assert!(
            enhanced
                .sources
                .iter()
                .any(|s| s.contains("conditional, not active"))
        );
        assert!(!enhanced.sources.iter().any(|s| s.contains("spell_damage_")));
        assert_eq!(enhanced.parts.len(), 1);
        let conditional = compute(&gear, &links, true);
        let breakdown = &conditional.parts[0].typed_damage;
        assert!(!breakdown.is_empty());
        assert!(breakdown.iter().all(|d| d.share_bps.is_none()));
        assert_eq!(
            breakdown.iter().map(|d| d.bounds[0]).sum::<f64>(),
            conditional.parts[0].minimum
        );
        assert!(conditional.parts[0].minimum > enhanced.parts[0].minimum);
        assert!(conditional.parts[0].dps.unwrap() > enhanced.parts[0].dps.unwrap());
        assert_eq!(conditional.parts[0].rate, enhanced.parts[0].rate);
        assert_eq!(conditional.effective_level, enhanced.effective_level);
        assert!(
            !conditional
                .sources
                .iter()
                .any(|s| s.contains("conditional, not active"))
        );
        assert_eq!(
            enhanced.parts[0].minimum,
            compute(&gear, &links, false).parts[0].minimum
        );
    }

    #[test]
    fn selected_gear_scope_changes_only_the_matching_actor_projection() {
        use calc::skill_system::{ActiveWeaponSet, GearContext, GearScope, Input, evaluate_group};
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let catalog = builds::drafts::Catalog::new(&root);
        let set_i = [
            json!({"slot":"main","name":"Set I caster","catalog_base_units":true,
            "craft_exact":true, "craft_stats":[["spell_damage_+%",100,"caster damage"]]}),
        ];
        let set_ii = [
            json!({"slot":"main","name":"Set II minions","catalog_base_units":true,
            "craft_exact":true, "craft_stats":[["minion_damage_+%",100,"minion damage"]]}),
        ];
        let equipment_i = GearContext::from_selected_set(ActiveWeaponSet::I, &set_i);
        let equipment_ii = GearContext::from_selected_set(ActiveWeaponSet::II, &set_ii);
        let baseline = GearContext::from_recorded(&[]);
        assert_eq!(equipment_i.scope(), GearScope::SetI);
        assert_eq!(equipment_ii.scope(), GearScope::SetII);
        assert_eq!(baseline.scope(), GearScope::Recorded);
        for wrong in [0, 3, 255] {
            let error = ActiveWeaponSet::try_from(wrong)
                .map(|set| GearContext::from_selected_set(set, &set_i))
                .err();
            assert_eq!(
                error,
                Some("Invalid active weapon set; skill calculations unavailable.")
            );
        }
        let compare = |id, gear| {
            let detail = catalog.skill_detail(id).unwrap();
            evaluate_group(
                id,
                Input {
                    detail: &detail,
                    base: 20,
                    equipment: gear,
                    links: Some(&[]),
                    passives: &Default::default(),
                },
            )
            .damage
            .unwrap()
            .parts[0]
                .minimum
        };
        let player = "Metadata/Items/Gem/SkillGemEntangle";
        let minion = "Metadata/Items/Gems/SkillGemSkeletalBrute";
        assert!(compare(player, equipment_i) > compare(player, baseline));
        assert_eq!(compare(player, equipment_ii), compare(player, baseline));
        assert!(compare(minion, equipment_ii) > compare(minion, baseline));
        assert_eq!(compare(minion, equipment_i), compare(minion, baseline));
        assert!(compare(player, equipment_i) > compare(player, equipment_ii));
    }

    #[test]
    fn exact_triggered_record_does_not_share_the_direct_same_named_groups() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let mut snapshot = calc::planned();
        snapshot["gems"] = json!([
            {"id":"Metadata/Items/Gems/SkillGemSpark","name":"Spark","lv":15,"links":[]},
            {"id":"Metadata/Items/Gem/SkillGemUniqueEarthboundTriggeredSpark","name":"Spark","lv":15,"links":[]}
        ]);
        let scopes = catalog_groups(&snapshot, vec![], &root, Default::default());
        assert_eq!(scopes.len(), 2);
        let trigger = scopes
            .iter()
            .find(|r| r.group_id.contains("Earthbound"))
            .unwrap();
        assert_eq!(trigger.actor, Actor::TriggeredAction);
        assert!(
            trigger
                .sources
                .iter()
                .any(|s| s.contains("granting item not verified"))
        );
        assert!(
            trigger
                .parts
                .iter()
                .all(|p| p.kind == calc::damage::Basis::BaseReference)
        );
        let gear = [
            json!({"slot":"main","name":"Strong caster QA","catalog_base_units":true,
                    "craft_exact":true,"craft_stats":[["spell_damage_+%",900,"caster damage"]]}),
        ];
        let reference = catalog_groups_projected(
            &snapshot,
            vec![],
            &root,
            Default::default(),
            calc::skill_system::GearContext::from_recorded(&gear),
        );
        let other = reference
            .iter()
            .find(|r| r.group_id.contains("Earthbound"))
            .unwrap();
        assert_eq!(
            trigger
                .parts
                .iter()
                .map(|p| (p.minimum, p.maximum))
                .collect::<Vec<_>>(),
            other
                .parts
                .iter()
                .map(|p| (p.minimum, p.maximum))
                .collect::<Vec<_>>()
        );
        let mut explicitly_granted = snapshot.clone();
        explicitly_granted["gems"][1]["origin"] = json!("item_granted");
        let explicit = catalog_groups(&explicitly_granted, vec![], &root, Default::default());
        assert!(!explicit.iter().any(|r| r.group_id.contains("Earthbound")));
        assert!(
            trigger
                .parts
                .iter()
                .all(|p| p.rate.is_none() && p.dps.is_none())
        );
        assert!(
            scopes
                .iter()
                .any(|r| r.actor == Actor::Player && r.group_id.ends_with("SkillGemSpark"))
        );
    }

    #[test]
    fn delayed_and_child_projectile_batch_never_turns_cast_time_into_dps() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let catalog = builds::drafts::Catalog::new(&root);
        let ids = [
            (
                "Metadata/Items/Gem/SkillGemBoneCage",
                "Spike explosion",
                347.,
            ),
            (
                "Metadata/Items/Gem/SkillGemLivingBombPlayer",
                "Seed explosion",
                481.,
            ),
            ("Metadata/Items/Gems/SkillGemEyeOfWinter", "Shard", 22.),
            ("Metadata/Items/Gems/SkillGemFrostBomb", "Detonation", 238.),
            ("Metadata/Items/Gems/SkillGemFrostbolt", "Projectile", 144.),
        ];
        for (id, label, min) in ids {
            let detail = catalog.skill_detail(id).unwrap();
            let result = calc::skill_system::evaluate_group(
                id,
                calc::skill_system::Input {
                    detail: &detail,
                    base: 20,
                    equipment: calc::skill_system::GearContext::from_recorded(&[]),
                    links: Some(&[]),
                    passives: &Default::default(),
                },
            );
            assert_eq!(
                result.coverage(),
                calc::skill_system::Coverage::ScopedCalculation,
                "{id}"
            );
            let report = result.damage.unwrap();
            assert_eq!(report.parts[0].name, label);
            assert_eq!(report.parts[0].minimum, min);
            assert!(report.parts[0].mana_per_use.is_some());
            assert!(
                report
                    .parts
                    .iter()
                    .all(|p| p.rate.is_none() && p.dps.is_none())
            );
        }
    }
    #[test]
    fn exact_support_rules_scope_hit_crit_and_unknown_repeat_cadence() {
        use calc::{
            skill_modifiers::HitModifiers,
            skill_resources::Support,
            skill_system::{Input, evaluate_group},
        };
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let catalog = builds::drafts::Catalog::new(&root);
        let id = "Metadata/Items/Gem/SkillGemEntangle";
        let detail = catalog.skill_detail(id).unwrap();
        let passives = HitModifiers::default();
        let compute = |links| {
            evaluate_group(
                id,
                Input {
                    detail: &detail,
                    base: 20,
                    equipment: calc::skill_system::GearContext::from_recorded(&[]),
                    links: Some(links),
                    passives: &passives,
                },
            )
            .damage
            .unwrap()
        };
        let base = compute(&[]);
        let controlled = "Metadata/Items/Gems/SupportGemControlledDestruction";
        let row = catalog.support_detail(controlled).unwrap();
        let controlled_link = [Support {
            id: controlled,
            name: "Controlled Destruction",
            detail: Some(&row),
        }];
        let linked = compute(&controlled_link);
        assert!(linked.parts[0].minimum > base.parts[0].minimum);
        assert_eq!(linked.parts[0].crit_chance, Some(0.));
        let echo = "Metadata/Items/Gem/SupportGemSpellCascade";
        let row = catalog.support_detail(echo).unwrap();
        let cascade = compute(&[Support {
            id: echo,
            name: "Spell Cascade",
            detail: Some(&row),
        }]);
        assert!(cascade.parts[0].minimum < base.parts[0].minimum);
        assert!(cascade.parts[0].rate.is_none() && cascade.parts[0].dps.is_none());
    }
}

/// Evaluate only the exact saved monster's audited child action, never a base
/// Bind Spectre hit or an action guessed from the monster's display name.
pub fn bound_spectre_basic(
    parent_id: &str,
    bound: Option<&str>,
    input: &calc::skill_system::Input<'_>,
    options: calc::minions::MinionOptions,
) -> Result<SkillReport, &'static str> {
    if parent_id != builds::drafts::BIND_SPECTRE {
        return Err("Only Bind Spectre can own the bound Spectre action.");
    }
    let id = bound.ok_or("Bind an exact monster to calculate its checked basic action.")?;
    let action = calc::spectre_basic::action_id(id)
        .ok_or("No checked basic-action damage for this exact bound Spectre.")?;
    calc::spectre_basic::evaluate(id, action, input, options)
}

/// Choose only an exact action belonging to the configured native bound actor.
pub fn bound_spectre_action(
    parent_id: &str,
    bound: Option<&str>,
    summon: Option<&Value>,
    input: &calc::skill_system::Input<'_>,
    options: calc::minions::MinionOptions,
) -> Result<SkillReport, &'static str> {
    if parent_id != builds::drafts::BIND_SPECTRE {
        return Err("Only Bind Spectre can own the bound Spectre action.");
    }
    if let Some((id, action)) =
        bound.and_then(|id| calc::spectre_projectile::action_id(id).map(|a| (id, a)))
    {
        return calc::spectre_projectile::evaluate(
            id,
            action,
            summon.ok_or("Missing exact summoned Spectre action.")?,
            input,
            options,
        );
    }
    bound_spectre_basic(parent_id, bound, input, options)
}

#[cfg(test)]
mod spectre_tests {
    use super::*;
    use builds::drafts::{BIND_SPECTRE, Catalog, Workspace};
    #[test]
    fn same_named_saved_spectres_keep_distinct_element_and_exact_effective_rank() {
        let root = catalog::default_release();
        let repo = Catalog::new(&root);
        let db = builds::Store::memory().unwrap();
        let bind = repo.skill_detail(BIND_SPECTRE).unwrap();
        let summon = repo.skill_detail(calc::spectre_projectile::SUMMON).unwrap();
        let mut builds = Vec::new();
        for suffix in ["01", "02"] {
            let b = db
                .create(&format!("Zealot {suffix}"), "Witch", "", false)
                .unwrap();
            let id = format!(
                "Metadata/Monsters/BoneCultists/BoneCultist_Zealots/BoneCultistZealot{suffix}"
            );
            let mut work = Workspace::default();
            work.place_skill(0, BIND_SPECTRE, &repo).unwrap();
            work.set_planned_gem_level(0, Some(17), &repo).unwrap();
            work.set_bound_spectre(Some(&id)).unwrap();
            db.save_workspace(b.id, 0, &work, &root).unwrap();
            builds.push(b);
        }
        let shared = calc::skill_modifiers::HitModifiers::default();
        for (build, name, range) in [
            (&builds[0], "Lightning", [158., 478.]),
            (&builds[1], "Fire", [272., 408.]),
        ] {
            let (_, saved) = db.load_workspace(build.id, &root).unwrap().unwrap();
            let gear = [
                serde_json::json!({"slot":"off","catalog_base_units":true,"craft_exact":true,
                "craft_stats":[["minion_skill_gem_level_+",3,"checked minion gem level"]]}),
            ];
            let input = calc::skill_system::Input {
                detail: &bind,
                base: u64::from(saved.loadout.groups()[0].level().unwrap()),
                equipment: calc::skill_system::GearContext::from_recorded(&gear),
                links: Some(&[]),
                passives: &shared,
            };
            let report = bound_spectre_action(
                BIND_SPECTRE,
                saved.bound_spectre(),
                Some(&summon),
                &input,
                Default::default(),
            )
            .unwrap();
            assert_eq!(report.name, "Lost Men Zealot");
            assert_eq!(report.effective_level, 20);
            assert!(report.parts[0].name.contains(name));
            assert_eq!([report.parts[0].minimum, report.parts[0].maximum], range);
            assert!(
                report.count.is_none()
                    && report.parts[0].rate.is_none()
                    && report.parts[0].dps.is_none()
            );
            assert!(
                bound_spectre_action(
                    BIND_SPECTRE,
                    saved.bound_spectre(),
                    None,
                    &input,
                    Default::default()
                )
                .is_err()
            );
        }
    }

    #[test]
    fn exact_bound_basic_is_unchanged_across_distinct_native_builds() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/poe2-1.0.0.4-native-seed-v1");
        let repo = Catalog::new(&root);
        let db = builds::Store::memory().unwrap();
        let ranger = db
            .create("Bound ranger", "Ranger", "Pathfinder", false)
            .unwrap();
        let witch = db
            .create("Bound witch", "Witch", "Infernalist", false)
            .unwrap();
        let actor = "Metadata/Monsters/PlagueBringer/PlagueBringer";
        let mut draft = Workspace::default();
        draft.place_skill(0, BIND_SPECTRE, &repo).unwrap();
        draft.set_bound_spectre(Some(actor)).unwrap();
        for b in [&ranger, &witch] {
            db.save_workspace(b.id, 0, &draft, &root).unwrap();
        }
        let reports = [&ranger, &witch].map(|b| {
            let (_, draft) = db.load_workspace(b.id, &root).unwrap().unwrap();
            let detail = repo.skill_detail(BIND_SPECTRE).unwrap();
            let items = draft.calculation_items(&root);
            let input = calc::skill_system::Input {
                detail: &detail,
                base: u64::from(draft.loadout.groups()[0].level().unwrap()),
                equipment: calc::skill_system::GearContext::from_selected_set(
                    calc::skill_system::ActiveWeaponSet::try_from(draft.weapon_view).unwrap(),
                    &items,
                ),
                links: Some(&[]),
                passives: &Default::default(),
            };
            let r = bound_spectre_basic(
                BIND_SPECTRE,
                draft.bound_spectre(),
                &input,
                Default::default(),
            )
            .unwrap();
            assert!(bound_spectre_basic(BIND_SPECTRE, None, &input, Default::default()).is_err());
            assert!(
                bound_spectre_basic(
                    BIND_SPECTRE,
                    Some("Plague Harvester"),
                    &input,
                    Default::default()
                )
                .is_err()
            );
            assert!(
                bound_spectre_basic(
                    "not Bind Spectre",
                    draft.bound_spectre(),
                    &input,
                    Default::default()
                )
                .is_err()
            );
            let hit = &r.parts[0];
            assert_eq!((hit.rate, hit.dps, r.count), (None, None, None));
            (
                r.name,
                r.effective_level,
                hit.minimum,
                hit.maximum,
                hit.average,
            )
        });
        assert_eq!(reports[0], reports[1]);
    }
}

/// Resolve a reviewed planned item grant, not a cuttable gem or an observed
/// equipment set. The exact active item and recorded compatible skill row must
/// coexist. Neither a catalog grant by itself nor an item name supplies a rank.
pub fn checked_item_skill_reference(
    model: &Value,
    exact_gem: &str,
    root: &std::path::Path,
) -> Option<calc::item_grant::PresenceChill> {
    use calc::item_grant::{CLASPED_SCEPTRE, HEART_OF_ICE, heart_of_ice};
    if exact_gem != HEART_OF_ICE {
        return None;
    }
    let equipment = calc::checked_snapshot_equipment(model).ok()?;
    let mut matching = equipment.iter().filter(|row| {
        row["id"] == CLASPED_SCEPTRE && matches!(row["slot"].as_str(), Some("main" | "off"))
    });
    let _owner = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    let source = catalog::exact(root, catalog::Module::Bases, CLASPED_SCEPTRE).ok()??;
    let data: Value = serde_json::from_str(&source.detail).ok()?;
    let [granted] = data["grants"].as_array()?.as_slice() else {
        return None;
    };
    if source.category != "Sceptres" || data["state"] != "released" || granted != exact_gem {
        return None;
    }
    let mut rows = array(&model["gems"])
        .iter()
        .filter(|row| row["id"] == exact_gem);
    let skill = rows.next()?;
    if rows.next().is_some() || !skill["links"].is_array() {
        return None;
    }
    // A counterfactual or unrecorded effective rank must not masquerade
    // as game state. Restate this exact planned rank only.
    let rank = skill["lv"]
        .as_u64()
        .filter(|level| (1..=20).contains(level))?;
    let detail = builds::drafts::Catalog::new(root).skill_detail(exact_gem)?;
    heart_of_ice(&detail, rank)
}

#[cfg(test)]
#[test]
#[ignore = "requires actual independently activated source"]
fn current_unique_grant_snapshot_uses_exact_selected_item() {
    use calc::skill_system::{ActiveWeaponSet, GearContext};
    use serde_json::json;
    let root = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
    catalog::verify_rule_catalog(&root).unwrap();
    let c = builds::drafts::Catalog::new(&root);
    let id = "Metadata/Items/Gems/SkillGemMistRaven";
    let row = c.gear_record(loadout::Slot::Body, "unique:407").unwrap();
    let group = json!({"id":id,"origin":"item_granted","lv":14,"links":[]});
    let legacy = json!({"id":id,"lv":14,"links":[]});
    let rows = [row.clone()];
    for set in [ActiveWeaponSet::I, ActiveWeaponSet::II] {
        let gear = GearContext::from_selected_set(set, &rows);
        assert_eq!(
            snapshot_grant_ownership(&group, &root, gear),
            GrantOwnership::Recorded
        );
        assert_eq!(
            snapshot_grant_ownership(&legacy, &root, gear),
            GrantOwnership::Recorded
        );
    }
    let missing = GearContext::from_recorded(&[]);
    assert_eq!(
        snapshot_grant_ownership(&group, &root, missing),
        GrantOwnership::Unresolved
    );
    assert_eq!(
        snapshot_grant_ownership(&legacy, &root, missing),
        GrantOwnership::Unresolved
    );
    let base = c
        .gear_record(
            loadout::Slot::Body,
            "Metadata/Items/Armours/BodyArmours/FourBodyDex13",
        )
        .unwrap();
    assert_eq!(
        snapshot_grant_ownership(&group, &root, GearContext::from_recorded(&[base])),
        GrantOwnership::Unresolved
    );
    let mut duplicated = row.clone();
    duplicated["slot"] = json!("head");
    assert_eq!(
        snapshot_grant_ownership(
            &group,
            &root,
            GearContext::from_recorded(&[duplicated.clone()])
        ),
        GrantOwnership::Unresolved
    );
    assert_eq!(
        snapshot_grant_ownership(
            &group,
            &root,
            GearContext::from_recorded(&[row, duplicated])
        ),
        GrantOwnership::Unresolved
    );
    let invalid = json!({"id":id,"origin":"item_granted","lv":41,"links":[]});
    assert_eq!(
        snapshot_grant_ownership(&invalid, &root, GearContext::from_recorded(&rows)),
        GrantOwnership::Unresolved
    );
}

#[cfg(test)]
#[test]
fn recorded_item_grant_is_owned_by_selected_base_without_reapplying_rank() {
    use calc::skill_system::{ActiveWeaponSet, GearContext};
    use serde_json::json;
    let root = catalog::default_release();
    let catalog = builds::drafts::Catalog::new(&root);
    let skill = "Metadata/Items/Gems/SkillGemExsanguinate";
    let base = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand8";
    assert_eq!(
        catalog::skill_grant_bases(&root, skill).unwrap(),
        vec![base.to_owned()]
    );
    let row = catalog.gear_record(loadout::Slot::MainHand, base).unwrap();
    let group =
        json!({"id":skill,"name":"Exsanguinate","origin":"item_granted","lv":20,"links":[]});
    let model = json!({"gems":[group.clone()],"tree":[]});
    let gear_rows = vec![row.clone()];
    let gear = GearContext::from_selected_set(ActiveWeaponSet::I, &gear_rows);
    assert_eq!(
        snapshot_grant_ownership(&group, &root, gear),
        GrantOwnership::Recorded
    );
    let results = catalog_groups_projected(&model, vec![], &root, Default::default(), gear);
    let report = results
        .iter()
        .find(|r| r.group_id == skill)
        .unwrap_or_else(|| panic!("{results:?}"));
    assert_eq!(report.effective_level, 20);
    assert!(!report.parts.is_empty());
    let mut modifiers = row.clone();
    modifiers["craft_exact"] = json!(true);
    modifiers["craft_stats"] = json!([[
        "physical_spell_skill_gem_level_+",
        4,
        "fixture exact level stat"
    ]]);
    let changed = [modifiers];
    let input = calc::skill_system::Input {
        detail: &catalog.skill_detail(skill).unwrap(),
        base: 20,
        equipment: GearContext::from_selected_set(ActiveWeaponSet::I, &changed)
            .with_recorded_item_rank(),
        links: Some(&[]),
        passives: &Default::default(),
    };
    assert_eq!(calc::skill_system::rank(&input).effective, 20);
    let none = GearContext::from_selected_set(ActiveWeaponSet::I, &[]);
    let set_two = GearContext::from_selected_set(ActiveWeaponSet::II, &gear_rows);
    for unavailable in [none, set_two] {
        assert_eq!(
            snapshot_grant_ownership(&group, &root, unavailable),
            GrantOwnership::Unresolved
        );
        assert!(
            catalog_groups_projected(&model, vec![], &root, Default::default(), unavailable)
                .is_empty()
        );
    }
    let mut ambiguous = row.clone();
    ambiguous["slot"] = json!("off");
    let both = [row, ambiguous];
    assert_eq!(
        snapshot_grant_ownership(&group, &root, GearContext::from_recorded(&both)),
        GrantOwnership::Unresolved
    );
    let legacy = json!({"id":skill,"lv":20,"links":[]});
    assert_eq!(
        snapshot_grant_ownership(&legacy, &root, none),
        GrantOwnership::Unresolved
    );
    let regular = json!({"id":"Metadata/Items/Gem/SkillGemEntangle","lv":20,"links":[]});
    assert_eq!(
        snapshot_grant_ownership(&regular, &root, none),
        GrantOwnership::NotItemGrant
    );
}

#[cfg(test)]
#[test]
fn exact_item_grant_has_presence_chill_and_no_hit_with_verified_owner() {
    use calc::item_grant::{CLASPED_SCEPTRE, HEART_OF_ICE};
    let root = catalog::default_release();
    let mut model = calc::planned();
    let result = checked_item_skill_reference(&model, HEART_OF_ICE, &root).unwrap();
    assert_eq!(result.recorded_rank, 13);
    assert_eq!(result.freeze_threshold_less_percent, 16);
    assert_eq!(result.chill_reference_cold, [1247, 1871]);
    let catalog = builds::drafts::Catalog::new(&root);
    let detail = catalog.skill_detail(HEART_OF_ICE).unwrap();
    for rank in [1, 13, 20, 40] {
        assert!(calc::item_grant::heart_of_ice(&detail, rank).is_some());
    }
    let mut retyped = detail.clone();
    retyped["effects"][0]["types"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!("Hit"));
    assert!(calc::item_grant::heart_of_ice(&retyped, 13).is_none());
    let groups = model["gems"].as_array_mut().unwrap();
    let item_group = groups
        .iter()
        .find(|r| r["id"] == HEART_OF_ICE)
        .unwrap()
        .clone();
    groups.push(item_group.clone());
    assert!(checked_item_skill_reference(&model, HEART_OF_ICE, &root).is_none());
    model["gems"].as_array_mut().unwrap().pop();
    model["gems"] = serde_json::json!([item_group]);
    assert!(checked_item_skill_reference(&model, HEART_OF_ICE, &root).is_some());
    model["items"]
        .as_array_mut()
        .unwrap()
        .retain(|i| i["id"] != CLASPED_SCEPTRE);
    assert!(checked_item_skill_reference(&model, HEART_OF_ICE, &root).is_none());
    assert!(
        evaluate_snapshot_groups(&model, &root, Default::default())
            .iter()
            .all(|report| report.group_id != HEART_OF_ICE)
    );
}

#[cfg(test)]
#[test]
fn staged_flameblast_and_volcano_are_not_a_channel_loop_or_projectile_sum() {
    use calc::staged_release::{StageOrigin, reference};
    let root = catalog::default_release();
    let data = builds::drafts::Catalog::new(&root);
    let flame = "Metadata/Items/Gems/SkillGemFlameblast";
    let volcano = "Metadata/Items/Gems/SkillGemVolcano";
    let cases = [
        (
            flame,
            "FlameblastPlayer",
            StageOrigin::IncludesFirst,
            10,
            250.,
            [244., 367.],
            [427., 642.25],
            [2074., 3119.5],
        ),
        (
            volcano,
            "VolcanoPlayer",
            StageOrigin::AfterFirst,
            4,
            800.,
            [129., 194.],
            [129., 194.],
            [709.5, 1067.],
        ),
    ];
    for (gem, id, origin, cap, unit, base, first, last) in cases {
        let detail = data.skill_detail(gem).unwrap();
        let proved = reference(gem, &detail, 20).unwrap();
        assert_eq!(
            (proved.exact_action, proved.origin, proved.base),
            (id, origin, base)
        );
        assert_eq!(
            (proved.base_crit_percent, proved.listed_unit_ms),
            (8., unit)
        );
        assert!(proved.at_stage(0).is_none());
        assert_eq!(proved.at_stage(1).unwrap().damage, first);
        assert_eq!(proved.at_stage(cap).unwrap().damage, last);
        assert!(proved.at_stage(cap + 1).is_none());
        assert!(reference(gem, &detail, 0).is_none());
        assert!(reference(gem, &detail, 41).is_none());
        let mut changed = detail.clone();
        changed["effects"][0]["always"] = serde_json::json!([]);
        assert!(reference(gem, &changed, 20).is_none());
        changed = detail.clone();
        changed["effects"][0]["id"] = serde_json::json!("unrelated");
        assert!(reference(gem, &changed, 20).is_none());
        let report = calc::skill_system::evaluate_group(
            gem,
            calc::skill_system::Input {
                detail: &detail,
                base: 20,
                equipment: calc::skill_system::GearContext::from_recorded(&[]),
                links: Some(&[]),
                passives: &Default::default(),
            },
        );
        assert!(
            report.damage.as_ref().is_ok_and(|r| r.repeatable.is_none()) || report.damage.is_err()
        );
    }
}

#[cfg(test)]
mod tagged_socket_rank_tests {
    use super::*;
    use builds::drafts::{Catalog, Workspace};
    use calc::skill_system::{self, ActiveWeaponSet, GearContext, Input};
    use loadout::Slot;
    use serde_json::json;
    use sockets::Socket;

    const WAND: &str = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2";
    const ENTANGLE: &str = "Metadata/Items/Gem/SkillGemEntangle";
    const VINES: &str = "Metadata/Items/Gem/SkillGemThrashingVines";
    const STORM: &str = "Metadata/Items/Gems/SkillGemThunderstorm";
    const FIREBALL: &str = "Metadata/Items/Gem/SkillGemFireball";

    #[test]
    fn every_released_tagged_core_is_projected_for_exact_tag_and_selected_weapon_set() {
        let root = catalog::default_release();
        let c = Catalog::new(&root);
        let rows = [
            (16, "totem", "Metadata/Items/Gem/SkillGemFlameEffigy"),
            (17, "curse", "Metadata/Items/Gems/SkillGemConductivity"),
            (18, "mark", "Metadata/Items/Gems/SkillGemAssassinsMark"),
            (19, "warcry", "Metadata/Items/Gem/SkillGemAncestralCry"),
            (20, "herald", "Metadata/Items/Gems/SkillGemHeraldOfAsh"),
            (21, "strike", "Metadata/Items/Gems/SkillGemArmourBreaker"),
            (22, "nova", "Metadata/Items/Gem/SkillGemBoneCage"),
            (23, "slam", "Metadata/Items/Gems/SkillGemEarthquake"),
            (24, "grenade", "Metadata/Items/Gem/SkillGemExplosiveGrenade"),
            (25, "hazard", "Metadata/Items/Gems/SkillGemClusterTrap"),
            (26, "plant", ENTANGLE),
            (27, "wind", "Metadata/Items/Gem/SkillGemCyclone"),
            (28, "storm", STORM),
        ];
        let mut w = Workspace::default();
        w.equip_base(Slot::MainHand, Some(WAND), &c).unwrap();
        w.level = Some(90);
        w.weapon_view = 2;
        w.equip_base(Slot::MainHand, Some(WAND), &c).unwrap();
        w.weapon_view = 1;
        let unrelated = c.skill_detail(FIREBALL).unwrap();
        for (number, tag, gem) in rows {
            let core = format!("SoulCoreSpecial{number}");
            let key = format!("{tag}_skill_gem_level_+");
            let detail = c.skill_detail(gem).unwrap();
            assert!(
                detail["tags"].as_array().unwrap().iter().any(|v| v == tag),
                "{gem} {tag}"
            );
            // Gem rank ownership is independent of whether the current weapon
            // can execute its action; only the actual selected gear is supplied.
            assert!(
                !unrelated["tags"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v == tag)
            );
            w.set_item_sockets(Slot::MainHand, Some(vec![Socket::Filled(core.clone())]), &c)
                .unwrap();
            let level_at = |set: u8, d: &Value, workspace: &Workspace| {
                let items = workspace.items_for_set(&root, set);
                let ctx =
                    GearContext::from_selected_set(ActiveWeaponSet::try_from(set).unwrap(), &items);
                skill_system::rank(&Input {
                    detail: d,
                    base: 20,
                    equipment: ctx,
                    links: Some(&[]),
                    passives: &Default::default(),
                })
            };
            let rank = level_at(1, &detail, &w);
            assert_eq!(rank.effective, 21, "{core} {gem}");
            assert!(
                rank.sources
                    .iter()
                    .any(|s| s.contains("Soul Core") && s.contains("socket 1")),
                "{core} {:?}",
                rank.sources
            );
            assert_eq!(w.items_for_set(&root, 1)[0]["socket_stats"][0][0], key);
            assert_eq!(
                level_at(1, &unrelated, &w).effective,
                20,
                "{core} affects unrelated gem"
            );
            assert_eq!(
                level_at(2, &detail, &w).effective,
                20,
                "{core} leaked across sets"
            );
            let mut ineligible = w.clone();
            ineligible.level = Some(49);
            assert_eq!(
                level_at(1, &detail, &ineligible).effective,
                20,
                "{core} ignored level gate"
            );
            // The identical limited augment may be used on a distinct set,
            // but only selected-set gear contributes at any one time.
            w.weapon_view = 2;
            w.set_item_sockets(Slot::MainHand, Some(vec![Socket::Filled(core)]), &c)
                .unwrap();
            assert_eq!(level_at(2, &detail, &w).effective, 21);
            w.set_item_sockets(Slot::MainHand, None, &c).unwrap();
            w.weapon_view = 1;
        }
        // A planned empty or unrecorded socket is not a rank bonus.
        for state in [Socket::Empty, Socket::Unknown] {
            w.set_item_sockets(Slot::MainHand, Some(vec![state]), &c)
                .unwrap();
            let items = w.items_for_set(&root, 1);
            let d = c.skill_detail(ENTANGLE).unwrap();
            let rank = skill_system::rank(&Input {
                detail: &d,
                base: 20,
                equipment: GearContext::from_selected_set(ActiveWeaponSet::I, &items),
                links: Some(&[]),
                passives: &Default::default(),
            });
            assert_eq!(rank.effective, 20);
        }
    }

    #[test]
    fn plant_storm_rank_proof_reaches_snapshot_and_draft_reports_without_magus_leakage() {
        let root = catalog::default_release();
        let c = Catalog::new(&root);
        let source = calc::planned();
        let baseline = evaluate_snapshot_groups(&source, &root, Default::default());
        let player = |reports: &[SkillReport], id: &str| {
            reports
                .iter()
                .find(|r| r.group_id == id && r.actor == calc::damage::Actor::Player)
                .map(|r| {
                    (
                        r.effective_level,
                        r.parts[0].minimum,
                        r.parts[0].maximum,
                        r.parts[0].dps,
                        r.parts[0].mana_per_use,
                    )
                })
                .unwrap()
        };
        let magus = |reports: &[SkillReport]| {
            reports
                .iter()
                .filter(|r| r.actor == calc::damage::Actor::DemonMagus)
                .map(|r| {
                    (
                        r.name.clone(),
                        r.effective_level,
                        r.parts[0].minimum,
                        r.parts[0].maximum,
                    )
                })
                .collect::<Vec<_>>()
        };
        assert!(!magus(&baseline).is_empty());
        for id in [ENTANGLE, VINES, STORM] {
            assert!(player(&baseline, id).0 > 0);
        }
        for (core, tag, boosted, excluded) in [
            ("SoulCoreSpecial26", "plant", [ENTANGLE, VINES], STORM),
            ("SoulCoreSpecial28", "storm", [STORM, STORM], ENTANGLE),
        ] {
            let mut model = source.clone();
            let mut w = builds::reference_equipment::planned_seed(&root, &model);
            w.set_item_sockets(Slot::MainHand, Some(vec![Socket::Filled(core.into())]), &c)
                .unwrap();
            let mut container = Workspace::default();
            container.equipment_edits[0] = Some(Box::new(w));
            builds::reference_equipment::project_planned(&root, &mut model, &container);
            let exact = builds::socket_projection::evaluate(&model).unwrap().fixture;
            let checked = calc::checked_snapshot_equipment(&exact).unwrap();
            let candidates = checked.iter().find(|r| r["slot"] == "main").unwrap()["stats"]
                .as_array()
                .unwrap();
            assert_eq!(
                candidates.last().unwrap()[0],
                format!("{tag}_skill_gem_level_+")
            );
            let reports = evaluate_snapshot_groups(&exact, &root, Default::default());
            assert_eq!(reports.len(), baseline.len());
            for id in boosted {
                let before = player(&baseline, id);
                let after = player(&reports, id);
                assert_eq!(after.0, before.0 + 1, "{id}");
                assert!(
                    after.1 >= before.1 && after.2 > before.2,
                    "{id} {before:?} {after:?}"
                );
                if let (Some(a), Some(b)) = (before.4, after.4) {
                    assert!(b >= a, "{id} incorrect mana rank");
                }
                assert!(
                    reports
                        .iter()
                        .find(|r| r.group_id == id && r.actor == calc::damage::Actor::Player)
                        .unwrap()
                        .sources
                        .iter()
                        .any(|s| s.contains("Soul Core") && s.contains("socket 1"))
                );
            }
            assert_eq!(player(&reports, excluded), player(&baseline, excluded));
            // The wearer's rank stat is not a minion allocation or minion gem
            // bonus. Do not silently transfer it to the Magus's cast skills.
            assert_eq!(magus(&reports), magus(&baseline));
            let mut tampered = exact.clone();
            let item = tampered["items"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|r| r["slot"] == "main")
                .unwrap();
            item["stats"].as_array_mut().unwrap().last_mut().unwrap()[1] = json!(999);
            assert!(calc::checked_snapshot_equipment(&tampered).is_err());
            // Forge a second instance in the other weapon. Both individual
            // socket records otherwise replay exactly, but the per-set limit
            // independently prevents double-counting the same Soul Core.
            let mut duplicate = exact.clone();
            let main = duplicate["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["slot"] == "main")
                .unwrap()
                .clone();
            let off = duplicate["items"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|r| r["slot"] == "off")
                .unwrap();
            off["sockets"] = main["sockets"].clone();
            off["socket_details"] = main["socket_details"].clone();
            off["socket_notes"] = main["socket_notes"].clone();
            off["stats"]
                .as_array_mut()
                .unwrap()
                .push(main["stats"].as_array().unwrap().last().unwrap().clone());
            assert_eq!(
                calc::checked_snapshot_equipment(&duplicate).unwrap_err(),
                "Repeated limited socket augment"
            );
        }
        // Native ordinary draft path consumes socket_stats before determining
        // damage and resource ranks, not merely the display projection.
        let mut draft = Workspace::default();
        draft.equip_base(Slot::MainHand, Some(WAND), &c).unwrap();
        draft.level = Some(90);
        for (i, id) in [ENTANGLE, VINES, STORM].into_iter().enumerate() {
            draft.place_skill(i, id, &c).unwrap();
            draft.set_planned_gem_level(i, Some(20), &c).unwrap();
        }
        let calc = |d: &Workspace| {
            evaluate_workspace_groups(d, &root, "Witch", "Infernalist", None).unwrap()
        };
        let before = calc(&draft);
        draft
            .set_item_sockets(
                Slot::MainHand,
                Some(vec![Socket::Filled("SoulCoreSpecial26".into())]),
                &c,
            )
            .unwrap();
        let after = calc(&draft);
        for id in [ENTANGLE, VINES] {
            assert_eq!(player(&after, id).0, player(&before, id).0 + 1);
            assert!(player(&after, id).2 > player(&before, id).2);
        }
        assert_eq!(player(&after, STORM), player(&before, STORM));
    }
}

#[cfg(test)]
#[test]
fn planned_header_ranks_use_the_shared_verified_snapshot_projection() {
    let root = catalog::default_release();
    let data = calc::planned();
    let ranks = snapshot_group_ranks(&data, &root);
    let reports = evaluate_snapshot_groups(&data, &root, Default::default());
    for id in [
        "Metadata/Items/Gem/SkillGemEntangle",
        "Metadata/Items/Gems/SkillGemSkeletalBrute",
    ] {
        let rank = &ranks[id];
        assert_eq!(
            rank.effective,
            reports
                .iter()
                .find(|r| r.group_id == id && r.actor != calc::damage::Actor::DemonMagus)
                .unwrap()
                .effective_level
        );
        assert!(rank.effective > 20 && !rank.sources.is_empty());
    }
    let curse = "Metadata/Items/Gems/SkillGemVulnerability";
    assert!(ranks[curse].effective > 20);
    assert!(!ranks.contains_key("Metadata/Items/Gem/SkillGemHeartOfIce"));
    let mut invalid = data.clone();
    let gem = invalid["gems"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|g| g["id"] == curse)
        .unwrap();
    gem["links"] = serde_json::json!([{"id":"unverified"}]);
    assert!(!snapshot_group_ranks(&invalid, &root).contains_key(curse));
}

#[cfg(test)]
#[test]
fn exact_linked_curse_sources_are_group_scoped_and_catalog_checked() {
    use calc::curse_triggers::{DOEDRES_UNDOING, IMMINENT_DOOM, LinkedEffect};
    use calc::skill_resources::Support;
    use calc::skill_system::{self, GearContext, Input};
    let release = catalog::default_release();
    let catalog = builds::drafts::Catalog::new(&release);
    let skill = catalog
        .skill_detail("Metadata/Items/Gems/SkillGemVulnerability")
        .unwrap();
    let doom = catalog.support_detail(IMMINENT_DOOM).unwrap();
    let frogs = catalog.support_detail(DOEDRES_UNDOING).unwrap();
    let passive = calc::skill_modifiers::HitModifiers::default();
    let evidence = |detail: &serde_json::Value, links: Option<&[Support<'_>]>| {
        skill_system::evaluate(Input {
            detail,
            base: 20,
            equipment: GearContext::from_recorded(&[]),
            links,
            passives: &passive,
        })
        .curse_trigger_sources
    };
    let link = Support {
        id: IMMINENT_DOOM,
        name: "Imminent Doom",
        detail: Some(&doom),
    };
    let ground = Support {
        id: DOEDRES_UNDOING,
        name: "Doedre's Undoing",
        detail: Some(&frogs),
    };
    let verified = evidence(&skill, Some(std::slice::from_ref(&link))).unwrap();
    assert_eq!(verified.parent_action, "VulnerabilityPlayer");
    assert_eq!(verified.parent_rank, 20);
    assert_eq!(verified.base_duration_seconds, 9.);
    assert_eq!(verified.base_cast_ms, 700.);
    assert_eq!(verified.base_application_delay_seconds, 1.5);
    assert!(!verified.curse_zone);
    assert!(matches!(
        verified.effects.as_slice(),
        [LinkedEffect::CurseRemoval {
            less_curse_duration_pct: 60,
            max_trigger_delay_ms: 400,
            ..
        }]
    ));
    let both = evidence(&skill, Some(&[link.clone(), ground.clone()])).unwrap();
    assert!(both.curse_zone);
    assert!(matches!(
        both.effects.as_slice(),
        [
            LinkedEffect::CurseRemoval { .. },
            LinkedEffect::GroundSpawn {
                spawn_interval_ms: 250,
                base_ground_area_limit: 2,
                displayed_toads_per_area_limit: 4,
                ..
            }
        ]
    ));
    assert!(evidence(&skill, None).is_none());
    assert!(evidence(&skill, Some(&[link.clone(), link.clone()])).is_none());
    let mut forged = doom.clone();
    forged["effects"][1]["id"] = serde_json::json!("DoomBlastPlayer");
    assert!(
        evidence(
            &skill,
            Some(&[Support {
                detail: Some(&forged),
                ..link.clone()
            }])
        )
        .is_none()
    );
    let mut persistent = skill.clone();
    persistent["effects"][0]["types"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!("Persistent"));
    assert!(evidence(&persistent, Some(&[link])).is_none());
}

#[cfg(test)]
mod versioned_source_calculation_tests {
    use calc::{
        skill_modifiers::HitModifiers,
        skill_resources::Support,
        skill_system::{GearContext, Input, evaluate_group},
    };
    use serde_json::Value;

    #[test]
    #[ignore = "requires exact independently captured Hotfix 2 semantic and calculator source"]
    fn actual_current_minion_engine_uses_resolved_actor_and_support_stats() {
        let root =
            std::path::PathBuf::from(std::env::var_os("EXILE_DIRECT_CURRENT_SOURCE").unwrap());
        let read = |file: &str| {
            serde_json::from_slice::<Value>(&std::fs::read(root.join(file)).unwrap()).unwrap()
        };
        let semantic = |file: &str| read(&format!("direct-semantic-export/{file}.min.json"));
        let calc = |file: &str| read(&format!("direct-calculator-export/{file}.min.json"));
        let skills = semantic("skills");
        let mut data =
            catalog::source_skills::normalize_gems(&semantic("skill_gems"), &skills).unwrap();
        catalog::source_actors::apply_current_basic_actions(
            &mut data,
            catalog::source_actors::Inputs {
                raw_skills: &skills,
                actors: &calc("Minions"),
                actor_actions: &calc("Skills/minion"),
                misc: &calc("Misc"),
                level_scaling: &semantic("level_scaling"),
                default_monster_stats: &semantic("default_monster_stats"),
            },
            &semantic("game_constants"),
        )
        .unwrap();
        let brute = &data["Metadata/Items/Gems/SkillGemSkeletalBrute"];
        let passives = HitModifiers::default();
        let run = |links: &[Support<'_>]| {
            evaluate_group(
                &brute.id,
                Input {
                    detail: &brute.detail,
                    base: 20,
                    equipment: GearContext::from_recorded(&[]),
                    links: Some(links),
                    passives: &passives,
                },
            )
            .damage
            .unwrap()
        };
        let base = run(&[]);
        assert_eq!(base.actor, calc::damage::Actor::Minion);
        let p = &base.parts[0];
        assert_eq!([p.minimum, p.maximum], [342., 636.]);
        assert_eq!(p.rate, Some(0.57));
        let support = &data["Metadata/Items/Gems/SupportGemFeedingFrenzyTwo"];
        let buffed = run(&[Support {
            id: &support.id,
            name: &support.name,
            detail: Some(&support.detail),
        }]);
        let bp = &buffed.parts[0];
        assert!(bp.minimum > p.minimum && bp.maximum > p.maximum);
        assert!(bp.dps.unwrap() > p.dps.unwrap());
        assert!(
            buffed
                .sources
                .iter()
                .any(|s| s.contains("feeding_frenzy_minion_damage_+%_final"))
        );
        let mastery = &data["Metadata/Items/Gems/SupportGemMinionMastery"];
        let rank_21 = run(&[Support {
            id: &mastery.id,
            name: &mastery.name,
            detail: Some(&mastery.detail),
        }]);
        assert_eq!(rank_21.effective_level, 21);
        let mut updated = mastery.detail.clone();
        updated["effects"][0]["levels"]["1"]["effects"][0]["sourceStats"]["supported_minion_skill_gem_level_+"] =
            serde_json::json!(2);
        let rank_22 = run(&[Support {
            id: &mastery.id,
            name: &mastery.name,
            detail: Some(&updated),
        }]);
        assert_eq!(rank_22.effective_level, 22);
        for (id, range) in [
            (
                "Metadata/Items/Gems/SkillGemSkeletalFrostMage",
                [132., 198.],
            ),
            ("Metadata/Items/Gems/SkillGemSkeletalStormMage", [21., 408.]),
        ] {
            let caster = &data[id];
            let eval = |links: &[Support<'_>]| {
                evaluate_group(
                    &caster.id,
                    Input {
                        detail: &caster.detail,
                        base: 20,
                        equipment: GearContext::from_recorded(&[]),
                        links: Some(links),
                        passives: &passives,
                    },
                )
                .damage
                .unwrap_or_else(|e| {
                    panic!(
                        "{id}: {e}; projected {:?}",
                        caster.detail["sourceMinionBasic"]
                    )
                })
            };
            let basic = eval(&[]);
            assert_eq!(basic.actor, calc::damage::Actor::Minion);
            let p = &basic.parts[0];
            assert_eq!([p.minimum, p.maximum], range, "{id}");
            assert_eq!(p.rate, Some(0.8));
            let rapid = data
                .values()
                .find(|g| g.name == "Rapid Casting II")
                .unwrap();
            let considered = data
                .values()
                .find(|g| g.name == "Considered Casting")
                .unwrap();
            let supported = eval(&[
                Support {
                    id: &rapid.id,
                    name: &rapid.name,
                    detail: Some(&rapid.detail),
                },
                Support {
                    id: &considered.id,
                    name: &considered.name,
                    detail: Some(&considered.detail),
                },
            ]);
            assert_eq!(supported.parts[0].rate, Some(0.82));
            assert!(supported.parts[0].dps.unwrap() > p.dps.unwrap());
        }
        println!(
            "Brute source-based damage {:?} → {:?}, exact Feeding Frenzy II and typed mastery ranks.",
            [p.minimum, p.maximum],
            [bp.minimum, bp.maximum]
        );
    }
    #[test]
    #[ignore = "requires independently SHA-verified versioned source fixture"]
    fn actual_patch_direct_spell_and_support_calculations() {
        let root =
            std::path::PathBuf::from(std::env::var_os("EXILE_VERIFIED_SOURCE_INPUTS").unwrap());
        let read = |file: &str| {
            serde_json::from_slice::<Value>(&std::fs::read(root.join(file)).unwrap()).unwrap()
        };
        let data = catalog::source_skills::normalize_gems(
            &read("rep-skill_gems.min.json"),
            &read("rep-skills.min.json"),
        )
        .unwrap();
        let passives = HitModifiers::default();
        let evaluate = |id: &str, detail: &Value, links: &[Support<'_>]| {
            evaluate_group(
                id,
                Input {
                    detail,
                    base: 20,
                    equipment: GearContext::from_recorded(&[]),
                    links: Some(links),
                    passives: &passives,
                },
            )
            .catalog
            .repeatable
        };
        let mut supported = 0;
        for g in data
            .values()
            .filter(|g| g.module == catalog::Module::Skills && g.detail["state"] == "released")
        {
            if let Some(output) = evaluate(&g.id, &g.detail, &[]) {
                assert!(output.dps.is_finite() && output.dps > 0.);
                assert!(output.source.contains("selected-version"));
                supported += 1;
            }
        }
        let entangle_id = "Metadata/Items/Gem/SkillGemEntangle";
        let entangle = &data[entangle_id];
        let base = evaluate(entangle_id, &entangle.detail, &[]).unwrap();
        assert_eq!(base.action_id, "EntanglePlayer");
        assert!((base.dps - 152.9 / 0.9).abs() < 1e-8, "{base:?}");
        let cold = &data["Metadata/Items/Gems/SupportGemColdInfusion"];
        let link = [Support {
            id: &cold.id,
            name: &cold.name,
            detail: Some(&cold.detail),
        }];
        let with_cold = evaluate(entangle_id, &entangle.detail, &link).unwrap();
        assert!((with_cold.dps - 191.4 / 0.9).abs() < 1e-8, "{with_cold:?}");
        println!(
            "Current source generic direct spell DPS across {supported} released gems; Entangle {:.6} -> {:.6} with exact Cold Attunement",
            base.dps, with_cold.dps
        );
        assert!(supported > 20);
    }
    #[test]
    #[ignore = "requires independently SHA-verified versioned source fixture"]
    fn actual_patch_weapon_coefficients_and_conversion_use_selected_source() {
        use serde_json::json;
        let root =
            std::path::PathBuf::from(std::env::var_os("EXILE_VERIFIED_SOURCE_INPUTS").unwrap());
        let read = |file: &str| {
            serde_json::from_slice::<Value>(&std::fs::read(root.join(file)).unwrap()).unwrap()
        };
        let data = catalog::source_skills::normalize_gems(
            &read("rep-skill_gems.min.json"),
            &read("rep-skills.min.json"),
        )
        .unwrap();
        let bases = read("rep-base_items.json");
        let classes = read("rep-item_classes.json");
        let passives = HitModifiers::default();
        let weapon = |b: &Value| json!({"slot":"main","name":b["name"],"source_item_class":b["item_class"],"source_item_schema":1,"catalog_base_units":true,"category":classes[b["item_class"].as_str().unwrap()]["name"],"properties":b["properties"]});
        let calculate = |id: &str, detail: &Value, b: &Value| {
            let gear = [weapon(b)];
            evaluate_group(
                id,
                Input {
                    detail,
                    base: 20,
                    equipment: GearContext::from_recorded(&gear),
                    links: Some(&[]),
                    passives: &passives,
                },
            )
            .damage
        };
        let staff = bases
            .as_object()
            .unwrap()
            .values()
            .find(|r| r["name"] == "Wrapped Quarterstaff")
            .unwrap();
        let wind = &data["Metadata/Items/Gems/SkillGemWindBlast"];
        let report = calculate(&wind.id, &wind.detail, staff).unwrap();
        assert_eq!(
            [report.parts[0].minimum, report.parts[0].maximum],
            [21., 36.]
        );
        let wind_dps = report.repeatable.unwrap();
        assert!((wind_dps.per_second - 1.05).abs() < 1e-8);
        assert!((wind_dps.dps - 29.925).abs() < 1e-8);
        let mut changed = wind.detail.clone();
        changed["effects"][0]["levels"]["20"]["attack_speed_multiplier"] = json!(-50);
        assert!(
            (calculate(&wind.id, &changed, staff)
                .unwrap()
                .repeatable
                .unwrap()
                .per_second
                - 0.7)
                .abs()
                < 1e-8
        );
        changed["effects"][0]["levels"]["20"]["attack_time"] = json!(150);
        assert!(
            calculate(&wind.id, &changed, staff)
                .unwrap()
                .repeatable
                .is_none()
        );
        let storm = &data["Metadata/Items/Gem/SkillGemStormWave"];
        let report = calculate(&storm.id, &storm.detail, staff).unwrap();
        assert_eq!(
            [report.parts[0].minimum, report.parts[0].maximum],
            [24., 41.]
        );
        assert_eq!(report.parts[0].typed_damage.len(), 2);
        assert!((report.repeatable.unwrap().dps - 34.125).abs() < 1e-8);
        let mut supported = 0;
        let mut rated = 0;
        for g in data
            .values()
            .filter(|g| g.module == catalog::Module::Skills && g.detail["state"] == "released")
        {
            let Ok(a) = calc::catalog_skill::evaluate(&g.detail, 20) else {
                continue;
            };
            let Some(action) = a
                .actions
                .iter()
                .find(|a| a.activity == calc::catalog_skill::Activity::Attack)
            else {
                continue;
            };
            let Some(base) = bases.as_object().unwrap().values().find(|r| {
                r["release_state"] == "released"
                    && r["properties"]["physical_damage_max"].is_u64()
                    && r["item_class"]
                        .as_str()
                        .is_some_and(|c| action.weapon_restrictions.iter().any(|w| w == c))
            }) else {
                continue;
            };
            if let Ok(report) = calculate(&g.id, &g.detail, base) {
                assert!(
                    report
                        .parts
                        .iter()
                        .all(|p| p.minimum <= p.maximum && p.minimum.is_finite())
                );
                assert!(
                    report
                        .sources
                        .iter()
                        .any(|s| s.contains("Exact current source stat sets"))
                );
                supported += 1;
                if let Some(rate) = report.repeatable {
                    assert!(rate.dps > 0. && rate.dps.is_finite());
                    rated += 1;
                }
            }
        }
        println!(
            "Current-source weapon hit contributions across {supported} released gems, explicit repeatable rates for {rated}."
        );
        assert!(supported > 35);
    }
}

#[test]
#[ignore = "requires actual independently activated current v13 source"]
fn current_granted_command_snapshot_and_workspace_parity() {
    let root = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
    catalog::verify_rule_catalog(&root).unwrap();
    let class = "Sorceress";
    let asc = "Sorceress3";
    let tree = catalog::tree_for(&root, class, Some(asc)).unwrap();
    let graph = passives::RouteGraph::with_ascendancy(&tree, class, asc).unwrap();
    let mut route = passives::RouteState::default();
    for target in ["34207", "25683"] {
        let path = graph.shortest_route(&route, target).unwrap().unwrap();
        route = graph.apply_route(&route, &path).unwrap();
    }
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(90);
    let primary = "Metadata/Items/Gem/SkillGemAscendancySummonFireDjinn";
    let meteor = "Metadata/Items/Gem/SkillGemAscendancyCommandFireDjinnMeteor";
    let reports = evaluate_workspace_groups(&w, &root, class, asc, Some(&route.to_json())).unwrap();
    let fire = reports.iter().find(|r| r.group_id == primary).unwrap();
    let m = reports.iter().find(|r| r.group_id == meteor).unwrap();
    assert_eq!(
        fire.minion_command.as_ref().unwrap().parts[0].hit_range,
        [376., 564.]
    );
    let command = m.minion_command.as_ref().unwrap();
    assert_eq!(command.parts[0].hit_range, [444., 666.]);
    assert_eq!(command.parts[1].hit_range, [1527., 2291.]);
    assert_eq!(command.effective_rank, 20);
    assert_eq!(command.actor_effective_rank, Some(20));
    assert_eq!(command.base_mana, Some(68.));
    assert!(command.parts[0].scoped_hit.is_some());
    assert!(m.count.is_none() && m.minion_roster_dps().is_none() && m.parts.is_empty());
    assert_eq!(w.skill_slots(&builds::drafts::Catalog::new(&root)).used, 0);
    let rows = route
        .all_allocated()
        .iter()
        .map(|id| serde_json::json!({"id":id,"allocation":"asc"}))
        .collect::<Vec<_>>();
    let mut snapshot = serde_json::json!({"character_class":class,"ascendancy":asc,"level":90,"tree":rows,"gems":[]});
    let captured = catalog_groups_projected(
        &snapshot,
        Vec::new(),
        &root,
        Default::default(),
        calc::skill_system::GearContext::from_recorded(&[]),
    );
    let cm = captured.iter().find(|r| r.group_id == meteor).unwrap();
    assert_eq!(
        serde_json::to_value(cm.minion_command.as_ref().unwrap()).unwrap(),
        serde_json::to_value(command).unwrap()
    );
    snapshot["gems"] =
        serde_json::json!([{"id":meteor,"origin":"item_granted","lv":20,"links":[]}]);
    assert!(
        !catalog_groups_projected(
            &snapshot,
            Vec::new(),
            &root,
            Default::default(),
            calc::skill_system::GearContext::from_recorded(&[])
        )
        .iter()
        .any(|r| r.group_id == meteor)
    );
    assert!(
        evaluate_workspace_groups(&w, &root, class, asc, None)
            .unwrap()
            .is_empty()
    );
}

#[test]
#[ignore = "requires actual independently activated current v13 source"]
fn current_djinn_intrinsic_and_owner_support_scope() {
    let release = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
    catalog::verify_rule_catalog(&release).unwrap();
    let class = "Sorceress";
    let asc = "Disciple of Varashta";
    let tree = catalog::tree_for(&release, class, Some(asc)).unwrap();
    let graph = passives::RouteGraph::with_ascendancy(&tree, class, asc).unwrap();
    let route_for = |targets: &[&str]| {
        let mut r = passives::RouteState::default();
        for target in targets {
            let path = graph.shortest_route(&r, target).unwrap().unwrap();
            r = graph.apply_route(&r, &path).unwrap();
        }
        r
    };
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(90);
    let primary = "Metadata/Items/Gem/SkillGemAscendancySummonFireDjinn";
    let meteor = "Metadata/Items/Gem/SkillGemAscendancyCommandFireDjinnMeteor";
    let route = route_for(&["34207", "25683"]);
    let evaluate = |w: &builds::drafts::Workspace, r: &passives::RouteState, options| {
        evaluate_workspace_groups_with_options(w, &release, class, asc, Some(&r.to_json()), options)
            .unwrap()
    };
    let range = |rows: &[SkillReport], id: &str| {
        rows.iter()
            .find(|r| r.group_id == id)
            .unwrap()
            .minion_command
            .as_ref()
            .unwrap()
            .parts[0]
            .scoped_hit
            .as_ref()
            .unwrap()
            .hit_range
    };
    let base = evaluate(&w, &route, Default::default());
    let plain = range(&base, meteor);
    assert_eq!(plain, [444., 666.]);
    let recent = evaluate(
        &w,
        &route,
        calc::minions::MinionOptions {
            recent_damaging_skills: Some(3),
            ..Default::default()
        },
    );
    for (got, old) in range(&recent, meteor).into_iter().zip(plain) {
        assert!((got - old * 1.3).abs() < 1e-8);
    }
    let cat = builds::drafts::Catalog::new(&release);
    let proof = builds::drafts::granted_command::GrantedCommand::checked(
        &tree, class, asc, &route, &cat, primary,
    )
    .unwrap();
    // Current support source explicitly excludes invulnerable Djinn
    // (MinionsAreUndamagable). Do not pretend these actor-wide supports fit.
    for id in [
        "Metadata/Items/Gems/SupportGemFeedingFrenzyTwo",
        "Metadata/Items/Gems/SupportGemMeatShieldTwo",
    ] {
        let before = w.clone();
        assert!(proof.set_support(&mut w, 0, Some(id), &cat).is_err());
        assert_eq!(w, before);
    }
    proof
        .set_support(
            &mut w,
            0,
            Some("Metadata/Items/Gems/SupportGemMinionMastery"),
            &cat,
        )
        .unwrap();
    let linked = evaluate(&w, &route, Default::default());
    let m = linked
        .iter()
        .find(|r| r.group_id == meteor)
        .unwrap()
        .minion_command
        .as_ref()
        .unwrap();
    assert_eq!(m.actor_effective_rank, Some(21));
    assert_eq!(m.effective_rank, 20);
    // Separate allocated Sand Djinn, exact unconditional native stat and
    // crit chance. No observed Critical Weakness stacks assumed.
    let sand_route = route_for(&["13289", "25653"]);
    let sand = evaluate(&w, &sand_route, Default::default());
    let action = sand
        .iter()
        .find(|r| r.group_id == "Metadata/Items/Gem/SkillGemAscendancySummonSandDjinn")
        .unwrap()
        .minion_command
        .as_ref()
        .unwrap();
    let hit = action.parts[0].scoped_hit.as_ref().unwrap();
    assert_eq!(hit.crit_bonus, Some(150.));
    assert!((hit.crit_weighted_average.unwrap() - 392.).abs() < 1e-8);
    assert!(
        action
            .actor_effects
            .iter()
            .any(|s| s.contains("Critical Weakness"))
    );
    let channel = sand
        .iter()
        .find(|r| r.group_id == "Metadata/Items/Gem/SkillGemAscendancyCommandSandDaggerSlam")
        .unwrap()
        .minion_command
        .as_ref()
        .unwrap();
    assert_eq!(channel.base_mana_per_minute, Some(2371.));
    assert!(channel.base_mana.is_none());
}

#[test]
#[ignore = "requires actual independently activated current v14 source"]
fn current_weapon_command_shared_group_and_exact_owner_parity() {
    let root = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
    catalog::verify_rule_catalog(&root).unwrap();
    let c = builds::drafts::Catalog::new(&root);
    let arsonist = "Metadata/Items/Gems/SkillGemSkeletalArsonist";
    let raven = "Metadata/Items/Gems/SkillGemSpiralingConspiracy";
    let staff = "Metadata/Items/Weapons/TwoHandWeapons/Staves/FourStaffUnique4";
    let tactician = "Metadata/Items/Gems/SkillGemAscendancySupportingFire";
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(90);
    w.place_skill(0, arsonist, &c).unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    w.equip_base(loadout::Slot::MainHand, Some(staff), &c)
        .unwrap();
    let item = w
        .item_grant_views(1, &c)
        .into_iter()
        .find(|r| r.owner.skill_id == raven)
        .unwrap();
    w.record_item_grant_rank(&item.owner, Some(20), &c).unwrap();
    let calc = |options| {
        evaluate_workspace_groups_with_options(&w, &root, "Witch", "Infernalist", None, options)
            .unwrap()
    };
    let get = |rows: &[SkillReport], id: &str| {
        rows.iter()
            .find(|r| r.group_id == id)
            .unwrap()
            .minion_command
            .clone()
            .unwrap()
    };
    let baseline = calc(Default::default());
    let a = get(&baseline, arsonist);
    assert_eq!(a.parts[0].hit_range, [297., 555.]);
    assert_eq!(
        a.weapon_context.as_ref().unwrap().ally_life_threshold,
        Some(1379.)
    );
    let r = get(&baseline, raven);
    assert_eq!(r.parts[0].hit_range, [599.5, 902.]);
    assert_eq!(r.parts[0].typed_base.len(), 2);
    let scoped = r.parts[0].scoped_hit.as_ref().unwrap();
    assert_eq!(scoped.hit_range, [599.5, 902.]);
    assert!((scoped.crit_weighted_average.unwrap() - 788.2875).abs() < 1e-8);
    assert!(
        baseline
            .iter()
            .find(|r| r.group_id == raven)
            .unwrap()
            .minion_roster_dps()
            .is_none()
    );
    assert_eq!(w.skill_slots(&c).used, 1);
    let mut swapped = w.clone();
    swapped.weapon_view = 2;
    let swapped = evaluate_workspace_groups(&swapped, &root, "Witch", "Infernalist", None).unwrap();
    assert!(swapped.iter().all(|r| r.group_id != raven));
    assert_eq!(get(&swapped, arsonist).parts[0].hit_range, [297., 555.]);
    let inputs = calc::minions::MinionOptions {
        command_ally: Some(calc::minion_commands::CommandAlly {
            maximum_life: 1200,
            current_life: 999,
            quality: 20,
            eligible_damageable_untargeted_minion: true,
        }),
        ..Default::default()
    };
    let selected = calc(inputs);
    let a = get(&selected, arsonist);
    assert_eq!(a.parts[0].hit_range, [297., 555.]);
    assert_eq!(
        a.weapon_context.as_ref().unwrap().extra_fire_from_ally,
        Some(144.)
    );
    assert_eq!(
        a.parts[0].scoped_hit.as_ref().unwrap().hit_range,
        [441., 699.]
    );
    let excluded = calc(calc::minions::MinionOptions {
        command_ally: Some(calc::minion_commands::CommandAlly {
            maximum_life: 1200,
            current_life: 999,
            quality: 20,
            eligible_damageable_untargeted_minion: false,
        }),
        ..Default::default()
    });
    let excluded = get(&excluded, arsonist);
    assert_eq!(
        excluded.weapon_context.as_ref().unwrap().eligible_ally,
        Some(false)
    );
    assert!(excluded.parts[0].scoped_hit.is_none());
    let invalid = calc(calc::minions::MinionOptions {
        command_ally: Some(calc::minion_commands::CommandAlly {
            maximum_life: 2000,
            current_life: 1500,
            quality: 20,
            eligible_damageable_untargeted_minion: true,
        }),
        ..Default::default()
    });
    let a = get(&invalid, arsonist);
    assert_eq!(
        a.weapon_context.as_ref().unwrap().eligible_ally,
        Some(false)
    );
    assert!(a.parts[0].scoped_hit.is_none());
    let tree = catalog::tree_for(&root, "Mercenary", Some("Tactician")).unwrap();
    let graph = passives::RouteGraph::with_ascendancy(&tree, "Mercenary", "Tactician").unwrap();
    let route = passives::RouteState::default();
    let path = graph.shortest_route(&route, "1988").unwrap().unwrap();
    let route = graph.apply_route(&route, &path).unwrap();
    let mut t = builds::drafts::Workspace::default();
    t.level = Some(90);
    let known =
        evaluate_workspace_groups(&t, &root, "Mercenary", "Tactician", Some(&route.to_json()))
            .unwrap();
    let tcmd = get(&known, tactician);
    assert_eq!(tcmd.parts[0].hit_range, [831.67, 1251.32]);
    let (sheet, _) = crate::saved_calculation::evaluate_saved_workspace(
        &t,
        &root,
        "Mercenary",
        "Tactician",
        Some(&route.to_json()),
        None,
    )
    .unwrap();
    let grant = builds::drafts::granted_command::GrantedCommand::checked(
        &tree,
        "Mercenary",
        "Tactician",
        &route,
        &c,
        tactician,
    )
    .unwrap();
    assert!(grant.free_base_reservation(&c));
    let strength = sheet.attributes[0];
    assert_eq!(
        sheet.minion_damage_increased, 20,
        "Exact allocated parent #762"
    );
    assert!(strength > 0);
    let scaled = tcmd.parts[0].scoped_hit.as_ref().unwrap();
    for (got, base) in scaled.hit_range.into_iter().zip(tcmd.parts[0].hit_range) {
        assert!(
            (got - base * (1. + (strength + sheet.minion_damage_increased) as f64 / 100.)).abs()
                < 1e-8,
            "got={got}, base={base}, str={strength}, command={}",
            serde_json::to_string(&tcmd).unwrap()
        );
    }
    assert!(
        tcmd.actor_effects
            .iter()
            .any(|s| s.contains(&format!("+{strength}% increased damage")))
    );

    let ledger = calc::campaign::set(
        &calc::campaign::empty("tactician-fixture").unwrap(),
        "ngamahu",
        calc::campaign::State::Claimed("str"),
    )
    .unwrap();
    let route_json = route.to_json();
    let campaign = evaluate_workspace_groups_with_campaign(
        &t,
        &root,
        "Mercenary",
        "Tactician",
        Some(&route_json),
        Some(&ledger),
        Default::default(),
    )
    .unwrap();
    let campaign_hit = get(&campaign, tactician).parts[0]
        .scoped_hit
        .clone()
        .unwrap();
    for ((got, previous), base) in campaign_hit
        .hit_range
        .into_iter()
        .zip(scaled.hit_range)
        .zip(tcmd.parts[0].hit_range)
    {
        assert!((got - previous - base * 0.05).abs() < 1e-8);
    }
    let conditions = crate::condition_report::workspace_with_campaign(
        &t,
        &root,
        "Mercenary",
        "Tactician",
        Some(&route_json),
        Some(&ledger),
    )
    .unwrap();
    let group = conditions
        .groups
        .iter()
        .find(|g| g.id == tactician)
        .expect("same allocated command");
    let hit = group
        .hits
        .iter()
        .find_map(|h| {
            h.types
                .iter()
                .find(|(kind, _)| kind.eq_ignore_ascii_case("physical"))
        })
        .expect("same command damage");
    assert_eq!(hit.1, campaign_hit.hit_range);
    assert_eq!(tcmd.weapon_context.unwrap().listed_volleys, Some(6.));
    assert!(
        evaluate_workspace_groups(&t, &root, "Mercenary", "Tactician", None)
            .unwrap()
            .iter()
            .all(|r| r.group_id != tactician)
    );
    let rows = route
        .all_allocated()
        .iter()
        .map(|id| serde_json::json!({"id":id,"allocation":"asc"}))
        .collect::<Vec<_>>();
    let snapshot = serde_json::json!({"character_class":"Mercenary","ascendancy":"Tactician","level":90,"tree":rows,"gems":[]});
    let captured = catalog_groups_projected(
        &snapshot,
        vec![],
        &root,
        Default::default(),
        calc::skill_system::GearContext::from_recorded(&[]),
    );
    assert_eq!(
        serde_json::to_value(get(&captured, tactician)).unwrap(),
        serde_json::to_value(get(&known, tactician)).unwrap()
    );
}

#[test]
#[ignore = "requires actual independently activated source v15"]
fn current_reaver_explicit_rage_and_utility_are_shared() {
    let release = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
    catalog::verify_rule_catalog(&release).unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(90);
    let reaver = "Metadata/Items/Gems/SkillGemSkeletalReaver";
    let brute = "Metadata/Items/Gems/SkillGemSkeletalBrute";
    for (i, id) in [reaver, brute].into_iter().enumerate() {
        w.place_skill(i, id, &c).unwrap();
        w.set_planned_gem_level(i, Some(20), &c).unwrap();
    }
    let get = |rage| {
        evaluate_workspace_groups_with_options(
            &w,
            &release,
            "Witch",
            "Infernalist",
            None,
            calc::minions::MinionOptions {
                minion_base_rage: rage,
                ..Default::default()
            },
        )
        .unwrap()
    };
    let base = get(None);
    let zero = get(Some(0));
    let full = get(Some(30));
    let row = |r: &[SkillReport], id| r.iter().find(|r| r.group_id == id).unwrap().clone();
    let basic = row(&base, reaver);
    let zero = row(&zero, reaver);
    let full_reaver = row(&full, reaver);
    assert_eq!(basic.parts[0].minimum, 65.);
    assert_eq!(basic.parts[0].maximum, 121.);
    assert_eq!(basic.parts[0].rate, Some(1.2));
    assert_eq!(zero.parts[0].dps, basic.parts[0].dps);
    assert_eq!(full_reaver.parts[0].minimum, 85.);
    assert_eq!(full_reaver.parts[0].maximum, 157.);
    assert_eq!(full_reaver.parts[0].rate, Some(2.29));
    assert_eq!(
        row(&base, brute).parts[0].dps,
        row(&full, brute).parts[0].dps
    );
    let command = basic.minion_command.unwrap();
    assert!(
        validate_minion_rage(&release, Some(31))
            .unwrap_err()
            .contains("verified base cap 30")
    );
    assert_eq!(command.name, "Enrage");
    assert_eq!(command.base_mana, Some(83.));
    assert_eq!(command.child_cooldown_ms, Some(4000.));
    assert!(command.parts.is_empty());
    assert!(command.actor_effects.iter().any(|s| s.contains("2 Rage")));
}

#[test]
#[ignore = "requires actual independently activated source v16"]
fn current_frost_mage_ice_armour_separate_recipient_reference() {
    let release = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
    catalog::verify_rule_catalog(&release).unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(90);
    let mage = "Metadata/Items/Gems/SkillGemSkeletalFrostMage";
    w.place_skill(0, mage, &c).unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    let read = |hit| {
        evaluate_workspace_groups_with_options(
            &w,
            &release,
            "Witch",
            "Infernalist",
            None,
            calc::minions::MinionOptions {
                ice_armour_recipient_hit: hit,
                ..Default::default()
            },
        )
        .unwrap()
        .into_iter()
        .find(|r| r.group_id == mage)
        .unwrap()
    };
    let base = read(None);
    let scoped = read(Some(1000.));
    assert_eq!(base.parts[0].dps, scoped.parts[0].dps);
    assert_eq!(base.parts[0].minimum, scoped.parts[0].minimum);
    let cmd = base.minion_command.unwrap();
    assert!(cmd.parts.is_empty());
    assert_eq!(cmd.base_mana, Some(173.));
    assert_eq!(cmd.mana_after_links, Some(173.));
    assert_eq!(cmd.child_cooldown_ms, Some(6000.));
    let ice = cmd.ice_armour.unwrap();
    assert_eq!(ice.reactive_cold_base, [107., 160.]);
    assert_eq!(ice.explicit_recipient_hit_after_ice_armour, None);
    let cmd = scoped.minion_command.unwrap();
    let ice = cmd.ice_armour.unwrap();
    assert_eq!(ice.explicit_recipient_hit_before_ice_armour, Some(1000.));
    assert_eq!(ice.explicit_recipient_hit_after_ice_armour, Some(600.));
    assert!(ice.recipient_counts_as_frozen);
}
