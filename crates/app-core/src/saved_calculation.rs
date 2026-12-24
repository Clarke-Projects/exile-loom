//! Canonical projection of an explicitly selected native workspace.
//! The GTK sheet and headless tool share this adapter and the same calc crates.
pub use crate::stat_explanation::explain_stat;
use builds::{
    Store,
    calculation_snapshot::{Read, RecordedScope},
    drafts::Workspace,
};
use calc::{
    campaign::Totals,
    draft_sheet::{PassiveInput, Sheet},
    skill_system::ActiveWeaponSet,
};
use passives::{
    RouteGraph, RouteState,
    jewels::JewelContext,
    weapon_sets::{Set, WeaponGraph, WeaponRoutes},
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct WorkspaceInput<'a> {
    pub workspace: &'a Workspace,
    pub release: &'a Path,
    pub tree: &'a catalog::Tree,
    pub route_graph: &'a RouteGraph,
    pub weapon_graph: Option<&'a WeaponGraph>,
    /// A context verified for this release and class, optionally reused by native views.
    pub jewel_context: Option<&'a JewelContext>,
    pub saved_route: &'a RouteState,
    pub base_attributes: [i64; 3],
    pub campaign: Totals,
}

pub fn active_passives(
    draft: &Workspace,
    saved: &RouteState,
    graph: Option<&WeaponGraph>,
) -> Result<BTreeSet<String>> {
    let Some(scope) = &draft.weapon_scope else {
        return Ok(saved.all_allocated());
    };
    let graph = graph.ok_or("Scoped allocation has no verified weapon graph.")?;
    let routes = WeaponRoutes::from_json(scope, graph)?;
    let set = match ActiveWeaponSet::try_from(draft.weapon_view)? {
        ActiveWeaponSet::I => Set::I,
        ActiveWeaponSet::II => Set::II,
    };
    Ok(routes
        .active(set)
        .into_iter()
        .chain(saved.ascendancy.iter().map(String::as_str))
        .map(str::to_owned)
        .collect())
}

/// A validated jewel effect contributes to an existing passive allocation;
/// it is not another node and must not consume the passive input budget.
pub struct RadiusPassiveInput {
    pub node: String,
    pub source: PassiveInput,
}

pub fn radius_passive_inputs(
    draft: &Workspace,
    release: &Path,
    graph: Option<&WeaponGraph>,
    active: &BTreeSet<String>,
    checked: Option<&JewelContext>,
) -> Result<Vec<RadiusPassiveInput>> {
    Ok(jewel_projection(draft, release, graph, active, checked)?.0)
}

type JewelProjection = (Vec<RadiusPassiveInput>, BTreeMap<String, u16>);
fn jewel_projection(
    draft: &Workspace,
    release: &Path,
    graph: Option<&WeaponGraph>,
    active: &BTreeSet<String>,
    checked: Option<&JewelContext>,
) -> Result<JewelProjection> {
    let Some(jewels) = &draft.jewels else {
        return Ok((Vec::new(), BTreeMap::new()));
    };
    let scope = draft
        .weapon_scope
        .as_ref()
        .ok_or("Radius jewel inputs require a saved scoped route.")?;
    let graph = graph.ok_or("Radius jewel inputs require a verified weapon graph.")?;
    let routes = WeaponRoutes::from_json(scope, graph)?;
    let owned;
    let context = if let Some(context) = checked {
        if context.release() != release || context.graph().class() != graph.class() {
            return Err("Radius jewel context belongs to a different catalog or class.".into());
        }
        context
    } else {
        owned = JewelContext::open(release, graph.class())?;
        &owned
    };
    let mut grouped = BTreeMap::<_, Vec<_>>::new();
    let effects = context.allocated_effects(Some(jewels), &routes, active)?;
    for line in effects.lines {
        grouped
            .entry((line.node, line.socket))
            .or_default()
            .push(line.description);
    }
    Ok((
        grouped
            .into_iter()
            .map(|((node, socket), stats)| {
                let source = PassiveInput {
                    id: if node == socket {
                        format!("jewel:{socket}")
                    } else {
                        format!("radius:{socket}:{node}")
                    },
                    name: if node == socket {
                        if jewels["socketed"][&socket]["id"] == passives::jewels::CONTROLLED {
                            format!("Controlled Metamorphosis in socket #{socket}")
                        } else {
                            format!("Ordinary jewel in socket #{socket}")
                        }
                    } else {
                        format!("Radius jewel in socket #{socket} on passive #{node}")
                    },
                    stats,
                };
                RadiusPassiveInput { node, source }
            })
            .collect(),
        effects.scales,
    ))
}

/// One projection of active passive effects, used by character, damage and
/// condition calculations. Keep jewel ownership separate from physical node
/// identity: adding an effect does not allocate another passive. Future
/// replacements/scaling must transform these rows before any consumer sees
/// them, rather than independently interpreting the raw tree.
pub struct EffectivePassives {
    pub nodes: Vec<PassiveInput>,
    pub jewels: Vec<RadiusPassiveInput>,
    pub scales: BTreeMap<String, u16>,
}
impl EffectivePassives {
    pub fn lines(&self) -> impl Iterator<Item = &PassiveInput> {
        self.nodes
            .iter()
            .chain(self.jewels.iter().map(|j| &j.source))
    }
    /// Bounded by allocated points; only changed nodes are returned. The
    /// catalog's base definitions remain separate from this live projection.
    pub fn changed_node_views(&self) -> BTreeMap<String, Value> {
        self.nodes.iter().filter_map(|node| {
            let factor = self.scales.get(&node.id).copied();
            let contributions = self.jewels.iter().filter(|j| j.node == node.id)
                .map(|j| serde_json::json!({"source":j.source.name,"stats":j.source.stats}))
                .collect::<Vec<_>>();
            if factor.is_none() && contributions.is_empty() { return None; }
            Some((node.id.clone(), serde_json::json!({
                "effect_percent":factor.unwrap_or(100),"stats":node.stats,"jewel_effects":contributions
            })))
        }).collect()
    }
}

pub fn effective_passives(
    workspace: &Workspace,
    release: &Path,
    data: &catalog::Tree,
    graph: Option<&WeaponGraph>,
    active: &BTreeSet<String>,
    checked: Option<&JewelContext>,
) -> Result<EffectivePassives> {
    let (jewels, scales) = jewel_projection(workspace, release, graph, active, checked)?;
    let nodes = data
        .nodes
        .iter()
        .filter(|node| active.contains(&node.id))
        .map(|node| {
            let raw: Value = serde_json::from_str(&node.raw)?;
            let mut stats = raw["stats"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(crate::game_text::clean_game_text)
                .collect::<Vec<_>>();
            if let Some(factor) = scales.get(&node.id) {
                let class = graph
                    .ok_or("Passive effect scaling needs a verified class graph.")?
                    .class();
                stats = passives::jewels::scaling::scale_lines(class, &node.id, &stats, *factor)?;
            }
            Ok(PassiveInput {
                id: node.id.clone(),
                name: node.name.clone(),
                stats,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(EffectivePassives {
        nodes,
        jewels,
        scales,
    })
}

/// Headless callers use the same validated scoped route and effective
/// projection without reconstructing the passive graph themselves.
pub fn saved_effective_node_views(
    workspace: &Workspace,
    release: &Path,
    tree: &catalog::Tree,
    class: &str,
    ascendancy: &str,
    route: Option<&Value>,
) -> Result<BTreeMap<String, Value>> {
    let saved = route
        .map(RouteState::from_json)
        .transpose()?
        .unwrap_or_default();
    let graph = RouteGraph::with_ascendancy(tree, class, ascendancy).map_err(|e| e.note())?;
    graph.validate(&saved).map_err(|e| e.note())?;
    let weapon = workspace
        .weapon_scope
        .as_ref()
        .map(|_| {
            builds::drafts::scoped_weapon_graph(release, tree, class, workspace.jewels.as_ref())
        })
        .transpose()?;
    let active = active_passives(workspace, &saved, weapon.as_ref())?;
    Ok(
        effective_passives(workspace, release, tree, weapon.as_ref(), &active, None)?
            .changed_node_views(),
    )
}

/// Only the provided canonical input is used; there is no profile fallback.
/// The caller may reuse already-loaded verified graph/catalog handles.
pub fn evaluate_workspace(
    input: WorkspaceInput<'_>,
) -> Result<(Sheet, crate::spirit_budget::Budget)> {
    let WorkspaceInput {
        workspace: w,
        release,
        tree: data,
        route_graph: graph,
        weapon_graph,
        jewel_context,
        saved_route: saved,
        base_attributes: base,
        campaign,
    } = input;
    if w.weapon_scope.is_some() {
        // The scoped route replaces main allocations, not the separately
        // saved Ascendancy. Ordinary routes are checked by attributes below.
        graph.validate(saved).map_err(|e| e.note())?;
    }
    let active = active_passives(w, saved, weapon_graph)?;
    let (chosen, unassigned, route_label) = if w.weapon_scope.is_some() {
        let mut selected = [0u64; 3];
        let mut blank = 0;
        for id in &active {
            if let Some(n) = graph.attribute_point_value(id) {
                if let Some(a) = w
                    .scope_attributes
                    .as_ref()
                    .unwrap_or(&saved.attributes)
                    .get(id)
                {
                    let ix = passives::Attribute::ALL
                        .iter()
                        .position(|k| k == a)
                        .unwrap_or_default();
                    selected[ix] += u64::from(n);
                } else {
                    blank += 1;
                }
            }
        }
        (
            selected,
            blank,
            Some(if w.weapon_view == 2 {
                "Set II"
            } else {
                "Set I"
            }),
        )
    } else {
        let (totals, unknown) = graph.attributes(saved).map_err(|e| e.note())?;
        (totals, unknown, None)
    };
    let attribute_choices = if w.weapon_scope.is_some() {
        w.scope_attributes.as_ref().unwrap_or(&saved.attributes)
    } else {
        &saved.attributes
    };
    let EffectivePassives {
        nodes,
        jewels: radius,
        ..
    } = effective_passives(w, release, data, weapon_graph, &active, jewel_context)?;
    let mut ordinary = nodes
        .into_iter()
        .filter(|node| {
            graph.attribute_point_value(&node.id).is_none()
                || !attribute_choices.contains_key(&node.id)
        })
        .collect::<Vec<_>>();
    for contribution in &radius {
        let owner = ordinary
            .iter_mut()
            .find(|row| row.id == contribution.node)
            .ok_or("Jewel contribution has no eligible active passive.")?;
        owner
            .stats
            .extend(contribution.source.stats.iter().cloned());
    }
    let items = crate::workspace_equipment::project(w, release, data, &active)?;
    let mut result = calc::draft_sheet::evaluate(calc::draft_sheet::Input {
        class: base,
        level: w.level,
        chosen,
        unassigned,
        ordinary: &ordinary,
        campaign,
        mana_from_one_sixth_of_life: active.contains(calc::BEIDATS_GAZE_PASSIVE),
        gear: items.context(),
    })?;
    for contribution in radius {
        let source = contribution.source;
        let owner = ordinary
            .iter()
            .find(|row| row.id == contribution.node)
            .ok_or("Jewel contribution has no eligible active passive.")?;
        for stat in source.stats {
            if let Ok(recoup) = &mut result.life_recoup {
                // Each new jewel row is appended after the original passive
                // lines. Rename the last matching still-unattributed source.
                if let Some(entry) = recoup.sources.iter_mut().rfind(|entry| {
                    matches!(&entry.source, calc::life_recoup::Source::Passive {
                        node, name, text,
                    } if node == &owner.id && name == &owner.name && text == &stat)
                }) && let calc::life_recoup::Source::Passive { name, .. } = &mut entry.source
                {
                    *name = source.name.clone();
                }
            }
            let passive_source = format!("{} #{}: {stat}", owner.name, owner.id);
            // Replace the contribution's generic node trace, not another
            // source of the same stat text (for example the original node).
            if let Some(existing) = result
                .sources
                .iter_mut()
                .rfind(|row| **row == passive_source)
            {
                *existing = format!("{}: {stat}", source.name);
            }
        }
    }
    if let Some(note) = items.ownership_note() {
        result.sources.push(note.to_owned());
        result
            .omitted_passives
            .retain(|line| !line.is_necromantic_talisman_ownership());
    }
    if let Some(scope) = route_label {
        result.sources.push(format!(
            "Active shared + {scope} route. Nodes from the other set are not counted."
        ));
    }
    let hound_roster = crate::ascendancy_grants::infernal_hound_roster(
        data,
        saved,
        &builds::drafts::Catalog::new(release),
    );
    let class_commands = builds::drafts::granted_command::GrantedCommand::allocated_on_graph(
        data,
        graph,
        saved,
        &builds::drafts::Catalog::new(release),
    );
    let unknown_grant = ordinary.iter().any(|node| {
        node.stats.iter().any(|line| {
            if hound_roster.is_some()
                && node.id == crate::ascendancy_grants::HOUND_NODE
                && line == crate::ascendancy_grants::HOUND_GRANT_STAT
            {
                return false;
            }
            if class_commands
                .iter()
                .any(|p| p.recognizes_grant_line(&node.id, line))
            {
                return false;
            }
            let lower = line.to_ascii_lowercase();
            lower.contains("grants skill") || lower.contains("grants the skill")
        })
    });
    let passives = calc::skill_modifiers::HitModifiers::from_passives(
        &ordinary
            .iter()
            .map(|row| (row.name.clone(), row.stats.clone()))
            .collect::<Vec<_>>(),
    );
    let variant_grants = crate::ascendancy_grants::selected_grants(
        graph,
        data,
        saved,
        &builds::drafts::Catalog::new(release),
    )?;
    let budget = crate::spirit_budget::draft_budget(
        w,
        release,
        items.wearer_rows(),
        &passives,
        &result,
        crate::spirit_budget::GrantBudget {
            unknown_direct: unknown_grant,
            hound_roster,
            variants: &variant_grants,
            class_commands: &class_commands,
        },
    );
    Ok((result, budget))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SavedRevisions {
    pub workspace: Option<i64>,
    pub route: Option<i64>,
    pub campaign: Option<i64>,
}

#[derive(Debug)]
pub struct Calculated {
    pub saved_id: i64,
    pub set: ActiveWeaponSet,
    pub level: Option<u8>,
    pub revisions: SavedRevisions,
    pub sheet: Sheet,
    pub spirit: crate::spirit_budget::Budget,
}

#[derive(Debug)]
pub enum Calculation {
    Workspace(Box<Calculated>),
    Unavailable {
        saved_id: i64,
        set: ActiveWeaponSet,
        scope: RecordedScope,
    },
    MissingBuild(i64),
}

/// Verify the provided catalog before linking it to the saved class/route.
/// Does not select, edit, or clone a build, and never opens a default store.
pub fn calculate_build(
    store: &Store,
    release: &Path,
    saved_id: i64,
    set: ActiveWeaponSet,
) -> Result<Calculation> {
    catalog::verify(release)?;
    let selected = match store.calculation_snapshot(saved_id, release)? {
        None => return Ok(Calculation::MissingBuild(saved_id)),
        Some(Read::Unsupported(scope)) => {
            return Ok(Calculation::Unavailable {
                saved_id,
                set,
                scope,
            });
        }
        Some(Read::Workspace(inputs)) => inputs,
    };
    let revisions = SavedRevisions {
        workspace: selected.workspace.as_ref().map(|(rev, _)| *rev),
        route: selected.route.as_ref().map(|(rev, _)| *rev),
        campaign: selected.campaign.as_ref().map(|(rev, _)| *rev),
    };
    let build = selected.build;
    let mut workspace = selected.workspace.map(|(_, w)| w).unwrap_or_default();
    workspace.weapon_view = match set {
        ActiveWeaponSet::I => 1,
        ActiveWeaponSet::II => 2,
    };
    let (sheet, spirit) = evaluate_saved_workspace(
        &workspace,
        release,
        &build.class,
        &build.ascendancy,
        selected.route.as_ref().map(|(_, r)| r),
        selected.campaign.as_ref().map(|(_, c)| c),
    )?;
    Ok(Calculation::Workspace(Box::new(Calculated {
        saved_id,
        set,
        level: workspace.level,
        revisions,
        sheet,
        spirit,
    })))
}

/// Evaluate a selected draft or an in-memory proposal candidate without
/// storing it. The caller supplies the same explicit set on `workspace` as
/// used for gear, passives, and active reservations.
pub fn evaluate_saved_workspace(
    workspace: &Workspace,
    release: &Path,
    class: &str,
    ascendancy: &str,
    route: Option<&Value>,
    campaign: Option<&Value>,
) -> Result<(Sheet, crate::spirit_budget::Budget)> {
    let saved_route = route
        .map(RouteState::from_json)
        .transpose()?
        .unwrap_or_default();
    let campaign = campaign
        .map(|c| calc::campaign::evaluate(c).map(|p| p.totals))
        .transpose()?
        .unwrap_or_default();
    let tree = catalog::tree_for(release, class, Some(ascendancy))?;
    let route_graph =
        RouteGraph::with_ascendancy(&tree, class, ascendancy).map_err(|e| e.note())?;
    let weapon_graph = workspace
        .weapon_scope
        .as_ref()
        .map(|_| {
            builds::drafts::scoped_weapon_graph(release, &tree, class, workspace.jewels.as_ref())
        })
        .transpose()?;
    evaluate_workspace(WorkspaceInput {
        workspace,
        release,
        tree: &tree,
        route_graph: &route_graph,
        weapon_graph: weapon_graph.as_ref(),
        jewel_context: None,
        saved_route: &saved_route,
        base_attributes: catalog::class_attributes(release, class)?,
        campaign,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stat_explanation::{Basis, Stat, Unavailable, Value};
    use builds::drafts::Catalog;
    use loadout::Slot;

    const WIND_DANCER: &str = "Metadata/Items/Gem/SkillGemWindDancer";
    const SCEPTRE: &str = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8";
    const WAND: &str = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2";

    struct TempStore(std::path::PathBuf);
    impl TempStore {
        fn new() -> Self {
            let path = std::env::temp_dir()
                .join(format!("exile-saved-calculation-{}", std::process::id()));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn open(&self) -> Store {
            Store::open(&self.0.join("fixture.sqlite")).unwrap()
        }
    }
    impl Drop for TempStore {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn controlled_metamorphosis_applies_penalty_and_direct_passive_for_exact_set() {
        let release = catalog::default_release();
        let mut w = Workspace::default();
        w.weapon_scope = Some(
            serde_json::json!({"schema":1,"class":"Witch","sharedPool":20,"perSetCap":3,
            "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],"set1":[],"set2":[]}),
        );
        let baseline = evaluate_saved_workspace(&w, &release, "Witch", "Infernalist", None, None)
            .unwrap()
            .0;
        w.jewels = Some(
            serde_json::json!({"schema":1,"catalog":catalog::DATASET,"socketed":{"28544":{
            "id":"unique:264","rarity":"Unique","mods":[],"variant":{"ring":4,"elemental_resistance":-15}}}}),
        );
        w.weapon_scope.as_mut().unwrap()["set1"] = serde_json::json!(["23738"]);
        let restored = Workspace::from_json(&w.to_json(), &release).unwrap();
        for set in [1, 2] {
            w.weapon_view = set;
            let (sheet, _) =
                evaluate_saved_workspace(&w, &release, "Witch", "Infernalist", None, None).unwrap();
            for element in 0..3 {
                assert_eq!(
                    sheet.resistance_contributions[element],
                    baseline.resistance_contributions[element] - 15
                );
            }
            assert_eq!(
                sheet.resistance_contributions[3],
                baseline.resistance_contributions[3]
            );
            let graph = builds::drafts::scoped_weapon_graph(
                &release,
                &catalog::tree(&release).unwrap(),
                "Witch",
                w.jewels.as_ref(),
            )
            .unwrap();
            let active = active_passives(&w, &RouteState::default(), Some(&graph)).unwrap();
            assert_eq!(active.contains("23738"), set == 1);
        }
        let mut invalid = restored;
        invalid.jewels = None;
        assert!(Workspace::from_json(&invalid.to_json(), &release).is_err());
    }

    #[test]
    fn runic_ward_actual_base_and_ordinary_socket_in_both_sets() {
        let release = catalog::default_release();
        let c = Catalog::new(&release);
        let mut w = Workspace::default();
        w.level = Some(90);
        w.equip_base(
            Slot::Body,
            Some("Metadata/Items/Armours/BodyArmours/FourBodyDex10EndgameVerisium"),
            &c,
        )
        .unwrap();
        w.equip_base(
            Slot::Helmet,
            Some("Metadata/Items/Armours/Helmets/FourHelmetInt1"),
            &c,
        )
        .unwrap();
        w.set_item_sockets(
            Slot::Helmet,
            Some(vec![sockets::Socket::Filled("RuneWard2Greater".into())]),
            &c,
        )
        .unwrap();
        let item = w
            .items(&release)
            .into_iter()
            .find(|r| r["slot"] == "head")
            .unwrap();
        assert_eq!(item["socket_stats"][0][0], "ward_regeneration_rate_+%");
        assert_eq!(item["socket_stats"][0][1], 16);
        for set in [1, 2] {
            w.weapon_view = set;
            let (sheet, _) =
                evaluate_saved_workspace(&w, &release, "Shadow", "Assassin", None, None).unwrap();
            let ward = sheet.runic_ward.unwrap();
            assert_eq!(ward.maximum, Some([107, 107]));
            assert!((ward.regeneration.unwrap()[0] - 6.206).abs() < 1e-8);
        }
        let legacy = calc::runic_ward::snapshot(&calc::planned()).unwrap();
        assert_eq!(legacy.maximum, Some([0, 0]));
        assert_eq!(legacy.regeneration, Some([0., 0.]));
    }

    #[test]
    fn exact_selected_formative_years_qualifies_spirit_without_auto_activating() {
        let path = std::env::temp_dir().join(format!(
            "exile-formative-years-spirit-{}",
            std::process::id()
        ));
        std::fs::create_dir(&path).unwrap();
        let fixture = TempStore(path);
        let release = catalog::default_release();
        let cat = Catalog::new(&release);
        let tree = catalog::tree(&release).unwrap();
        let graph = RouteGraph::with_ascendancy(&tree, "Duelist", "Duelist1").unwrap();
        let mut route = RouteState::default();
        for node in ["45394", "30726", "1276", "57008"] {
            route = graph.toggle(&route, node).unwrap();
        }
        assert_eq!(graph.ascendancy_spent(&route), 4);
        let store = fixture.open();
        let build = store
            .create("Spirit variant QA", "Duelist", "Master at Arms", false)
            .unwrap();
        let unrelated = store
            .create("Spirit variant QA", "Witch", "Infernalist", false)
            .unwrap();
        let mut w = Workspace::default();
        w.equip_base(Slot::MainHand, Some(SCEPTRE), &cat).unwrap();
        w.place_skill(0, WIND_DANCER, &cat).unwrap();
        w.record_reservation(1, WIND_DANCER, Some(1), &cat).unwrap();
        w.weapon_view = 2;
        w.equip_base(Slot::MainHand, Some(SCEPTRE), &cat).unwrap();
        w.record_reservation(2, WIND_DANCER, Some(0), &cat).unwrap();
        store.save_workspace(build.id, 0, &w, &release).unwrap();
        store.select(unrelated.id).unwrap();
        let mut rev = 0;
        for (parent, effect, reserving) in [
            ("30726", None, false),
            ("57008", Some(60964), false), // selected stat-only variant
            ("30726", Some(19496), false), // Blades of the Blackguard
            ("30726", Some(49529), true),  // Blood of the Arena
            ("30726", Some(52303), false), // Sand of the Dunes
            ("30726", None, false),        // explicitly cleared
        ] {
            route = graph.set_ascendancy_effect(&route, parent, effect).unwrap();
            rev = fixture
                .open()
                .save_route_at(build.id, rev, &route.to_json(), &release)
                .unwrap();
            // Reopen the selected build; the other build stays active.
            let reopened = fixture.open();
            let backup_before = reopened.export_backup(build.id).unwrap();
            for (set, existing) in [(ActiveWeaponSet::I, 30.), (ActiveWeaponSet::II, 0.)] {
                let Calculation::Workspace(result) =
                    calculate_build(&reopened, &release, build.id, set).unwrap()
                else {
                    panic!("expected verified workspace")
                };
                assert_eq!(result.spirit.known_reserved, Some(existing));
                assert_eq!(result.sheet.spirit_pool, Some(100.));
                assert_eq!(
                    result.spirit.available,
                    (!reserving).then_some(100. - existing)
                );
                if reserving {
                    assert_eq!(result.spirit.unresolved.len(), 1);
                    let note = &result.spirit.unresolved[0];
                    assert!(note.contains("passive #30726, effect #49529"));
                    assert!(note.contains("Blood of the Arena"));
                    assert!(note.contains("WeaponmasterBloodLossReservationPlayer"));
                } else {
                    assert!(result.spirit.unresolved.is_empty());
                }
            }
            assert_eq!(reopened.active().unwrap(), unrelated.id);
            assert_eq!(reopened.export_backup(build.id).unwrap(), backup_before);
        }
    }

    #[test]
    fn exact_unresolved_bannerlord_grant_qualifies_spirit_only_after_selection() {
        let release = catalog::default_release();
        let tree = catalog::tree(&release).unwrap();
        let g = RouteGraph::with_ascendancy(&tree, "Duelist", "Duelist2").unwrap();
        let route = g.toggle(&RouteState::default(), "3731").unwrap();
        let route = g.toggle(&route, "36189").unwrap();
        let selected = g
            .set_ascendancy_effect(&route, "36189", Some(20710))
            .unwrap();
        let w = Workspace::default();
        for (route, complete) in [(route, true), (selected, false)] {
            let (_, spirit) = evaluate_workspace(WorkspaceInput {
                workspace: &w,
                release: &release,
                tree: &tree,
                route_graph: &g,
                weapon_graph: None,
                jewel_context: None,
                saved_route: &route,
                base_attributes: catalog::class_attributes(&release, "Duelist").unwrap(),
                campaign: Totals {
                    spirit: 42,
                    ..Totals::default()
                },
            })
            .unwrap();
            assert_eq!(spirit.available, complete.then_some(42.));
            if !complete {
                assert_eq!(spirit.known_reserved, None);
                assert!(spirit.unresolved[0].contains("passive #36189, effect #20710"));
                assert!(spirit.unresolved[0].contains("No unique checked skill grant"));
            }
        }
    }

    #[test]
    fn free_infernal_hound_grant_and_loyal_pack_never_spend_spirit() {
        let release = catalog::default_release();
        let tree = catalog::tree_for(&release, "Witch", Some("Infernalist")).unwrap();
        let graph = RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
        let mut route = RouteState::default();
        let w = Workspace::default();
        let calc = |route: &RouteState, w: &Workspace| {
            evaluate_workspace(WorkspaceInput {
                workspace: w,
                release: &release,
                tree: &tree,
                route_graph: &graph,
                weapon_graph: None,
                jewel_context: None,
                saved_route: route,
                base_attributes: catalog::class_attributes(&release, "Witch").unwrap(),
                campaign: Totals {
                    spirit: 42,
                    ..Totals::default()
                },
            })
            .unwrap()
            .1
        };
        assert_eq!(calc(&route, &w).available, Some(42.));
        for id in ["39470", "17754"] {
            route = graph.toggle(&route, id).unwrap();
        }
        let one = calc(&route, &w);
        assert_eq!(one.available, Some(42.), "{:?}", one.unresolved);
        assert!(one.lines.iter().any(|s| s.contains("granted roster 1")));
        for id in ["770", "10694"] {
            route = graph.toggle(&route, id).unwrap();
        }
        let three = calc(&route, &w);
        assert_eq!(three.available, Some(42.), "{:?}", three.unresolved);
        assert!(three.lines.iter().any(|s| s.contains("granted roster 3")));
        assert_eq!(three.known_reserved, Some(0.));
        let c = Catalog::new(&release);
        let grant = builds::drafts::hound_grant::HoundGrant::checked(
            &tree,
            "Witch",
            "Infernalist",
            &route,
            &c,
        )
        .unwrap();
        let mut linked = w.clone();
        linked
            .set_hound_support(
                grant,
                0,
                Some("Metadata/Items/Gems/SupportGemMeatShieldTwo"),
                &c,
            )
            .unwrap();
        linked.record_hound_count(grant, 1, Some(3), &c).unwrap();
        let linked_calc = calc(&route, &linked);
        assert_eq!(
            linked_calc.available,
            Some(42.),
            "{:?}",
            linked_calc.unresolved
        );
        assert_eq!(linked_calc.known_reserved, Some(0.));

        let mut altered = tree.clone();
        let node = altered.nodes.iter_mut().find(|n| n.id == "17754").unwrap();
        let mut raw: serde_json::Value = serde_json::from_str(&node.raw).unwrap();
        raw["grantedSkill"]["baseType"] = serde_json::Value::from("Other skill");
        node.raw = raw.to_string();
        assert!(
            crate::ascendancy_grants::infernal_hound_roster(
                &altered,
                &route,
                &Catalog::new(&release)
            )
            .is_none()
        );
    }

    #[test]
    fn exact_saved_sets_and_reservations_follow_reopened_build_without_writes() {
        let fixture = TempStore::new();
        let data = catalog::default_release();
        let catalogue = Catalog::new(&data);
        let store = fixture.open();
        let edited = store
            .create("Identical name", "Witch", "Infernalist", false)
            .unwrap();
        let independent = store
            .create("Identical name", "Ranger", "Pathfinder", false)
            .unwrap();
        let empty = calculate_build(&store, &data, edited.id, ActiveWeaponSet::I).unwrap();
        assert_eq!(
            explain_stat(&empty, Stat::MaximumLife).value,
            Err(Unavailable::MissingLevel)
        );
        assert_eq!(
            explain_stat(&empty, Stat::FireResistanceContribution).value,
            Ok((Value::Integer(0), Basis::BeforeAreaPenaltiesAndCaps))
        );
        let tree = catalog::tree(&data).unwrap();
        let graph = RouteGraph::with_ascendancy(&tree, &edited.class, &edited.ascendancy).unwrap();
        let empty = RouteState {
            budget: Some(40),
            ..RouteState::default()
        };
        let id = graph
            .allocatable_frontier(&empty)
            .into_iter()
            .next()
            .unwrap();
        let route = graph.toggle(&empty, &id).unwrap();

        let mut workspace = Workspace::default();
        workspace.level = Some(60);
        workspace
            .equip_base(Slot::MainHand, Some(SCEPTRE), &catalogue)
            .unwrap();
        workspace.place_skill(0, WIND_DANCER, &catalogue).unwrap();
        workspace
            .record_reservation(1, WIND_DANCER, Some(1), &catalogue)
            .unwrap();
        workspace.weapon_view = 2;
        workspace
            .equip_base(Slot::MainHand, Some(WAND), &catalogue)
            .unwrap();
        store
            .save_workspace(edited.id, 0, &workspace, &data)
            .unwrap();
        store
            .save_route_at(edited.id, 0, &route.to_json(), &data)
            .unwrap();
        store.select(independent.id).unwrap();
        drop(store);

        let store = fixture.open();
        let before = store.export_backup(edited.id).unwrap();
        let i = calculate_build(&store, &data, edited.id, ActiveWeaponSet::I).unwrap();
        let ii = calculate_build(&store, &data, edited.id, ActiveWeaponSet::II).unwrap();
        let other = calculate_build(&store, &data, independent.id, ActiveWeaponSet::I).unwrap();
        assert_eq!(
            explain_stat(&i, Stat::AvailableSpirit).value,
            Ok((
                Value::Number(70.0),
                Basis::AvailableAfterVerifiedReservation
            ))
        );
        assert_eq!(
            explain_stat(&ii, Stat::SpiritPool).value,
            Ok((Value::Number(0.0), Basis::VerifiedSubtotal))
        );
        assert_eq!(
            explain_stat(&ii, Stat::AvailableSpirit).value,
            Err(Unavailable::UnverifiedReservation)
        );
        assert_eq!(
            explain_stat(&other, Stat::MaximumLife).value,
            Err(Unavailable::MissingLevel)
        );
        assert!(explain_stat(&i, Stat::MaximumLife).value.is_ok());
        let Calculation::Workspace(r) = i else {
            panic!("expected native workspace")
        };
        assert_eq!(
            r.revisions,
            SavedRevisions {
                workspace: Some(1),
                route: Some(1),
                campaign: None
            }
        );
        let cited = r.sheet.sources.iter().any(|line| line.contains(&id))
            || r.sheet.omitted_passives.iter().any(|line| line.id == id);
        assert!(
            cited,
            "allocated passive #{id} has no provenance: {:?}",
            r.sheet.sources
        );
        assert_eq!(store.active().unwrap(), independent.id);
        assert_eq!(store.export_backup(edited.id).unwrap(), before);
        assert_eq!(
            store
                .load_workspace(edited.id, &data)
                .unwrap()
                .unwrap()
                .1
                .weapon_view,
            2
        );

        workspace
            .record_reservation(2, WIND_DANCER, Some(0), &catalogue)
            .unwrap();
        store
            .save_workspace(edited.id, 1, &workspace, &data)
            .unwrap();
        drop(store);
        let store = fixture.open();
        let after = calculate_build(&store, &data, edited.id, ActiveWeaponSet::II).unwrap();
        assert_eq!(
            explain_stat(&after, Stat::KnownSpiritReservation).value,
            Ok((Value::Number(0.0), Basis::KnownActiveReservationSubtotal))
        );
        assert_eq!(
            explain_stat(&after, Stat::AvailableSpirit).value,
            Ok((Value::Number(0.0), Basis::AvailableAfterVerifiedReservation))
        );
    }

    #[test]
    fn ordinary_jewel_applies_to_both_sets_once_in_shared_character_skill_and_conditions() {
        use calc::conditions::{Condition, Metric};
        let release = catalog::default_release();
        let tree = catalog::tree_for(&release, "Witch", None).unwrap();
        let graph = RouteGraph::new(&tree, "Witch").unwrap();
        let weapon_graph = WeaponGraph::new(&tree, "Witch").unwrap();
        let mut w = Workspace::default();
        let route = RouteState::default();
        w.weapon_scope = Some(serde_json::json!({
            "schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
            "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
            "set1":["63545"],"set2":["41905"],
        }));
        let record = serde_json::json!({"schema":1,"catalog":catalog::DATASET,
        "socketed":{"28544":{"id":"Metadata/Items/Jewels/JewelDiamond","rarity":"Rare","mods":[
          {"id":"JewelImpaleSurpassingExtract","roll":10},{"id":"JewelMinionDamage","roll":12},
          {"id":"JewelFreezeAmount","roll":18},{"id":"JewelCastSpeed","roll":4}
        ]}}});
        let evaluate = |w: &Workspace| {
            evaluate_workspace(WorkspaceInput {
                workspace: w,
                release: &release,
                tree: &tree,
                route_graph: &graph,
                weapon_graph: Some(&weapon_graph),
                jewel_context: None,
                saved_route: &route,
                base_attributes: [7, 7, 15],
                campaign: Totals::default(),
            })
            .unwrap()
            .0
        };
        for set in [1, 2] {
            w.weapon_view = set;
            w.jewels = None;
            let baseline = evaluate(&w);
            let before =
                crate::condition_report::workspace(&w, &release, "Witch", "", None).unwrap();
            w.jewels = Some(record.clone());
            let sheet = evaluate(&w);
            let after =
                crate::condition_report::workspace(&w, &release, "Witch", "", None).unwrap();
            assert_eq!(
                sheet.minion_damage_increased - baseline.minion_damage_increased,
                12
            );
            assert_eq!(
                sheet.cast_speed_increased - baseline.cast_speed_increased,
                4
            );
            let active = active_passives(&w, &route, Some(&weapon_graph)).unwrap();
            let hit = crate::skills::workspace_hit_modifiers(
                &w,
                &release,
                &tree,
                &active,
                Some(&weapon_graph),
                None,
            )
            .unwrap();
            assert_eq!(
                hit.sources()
                    .iter()
                    .filter(|s| s.contains("Ordinary jewel in socket #28544")
                        && s.contains("4% increased Cast Speed"))
                    .count(),
                1
            );
            let effect = |r: &crate::condition_report::Report, c, m| {
                r.global
                    .player
                    .modifier(c, m)
                    .map_or((0., 0.), |a| (a.added, a.increased))
            };
            assert_eq!(
                effect(&after, Condition::Freeze, Metric::Buildup).1
                    - effect(&before, Condition::Freeze, Metric::Buildup).1,
                18.
            );
            assert_eq!(
                effect(
                    &after,
                    Condition::Impale,
                    Metric::ImpaleSurpassingExtractionChance
                )
                .0 - effect(
                    &before,
                    Condition::Impale,
                    Metric::ImpaleSurpassingExtractionChance
                )
                .0,
                10.
            );
            assert!(
                after
                    .global
                    .minion
                    .modifier(Condition::Impale, Metric::ImpaleSurpassingExtractionChance)
                    .is_none()
            );
        }
    }

    #[test]
    fn expanded_ordinary_jewel_mods_use_existing_damage_and_condition_engine() {
        use calc::{
            conditions::{Condition, Metric},
            skill_modifiers::DamageType,
        };
        let release = catalog::default_release();
        let tree = catalog::tree_for(&release, "Witch", None).unwrap();
        let graph = WeaponGraph::new(&tree, "Witch").unwrap();
        let route = RouteState::default();
        let mut w = Workspace::default();
        w.weapon_scope = Some(
            serde_json::json!({"schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
            "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
            "set1":["63545"],"set2":["41905"]}),
        );
        let record = serde_json::json!({"schema":1,"catalog":catalog::DATASET,
        "socketed":{"28544":{"id":"Metadata/Items/Jewels/JewelDiamond","rarity":"Rare","mods":[
          {"id":"JewelPhysicalDamage","roll":12},{"id":"JewelPoisonDamage","roll":12},
          {"id":"JewelAdditionalMaximumImpale","roll":2},{"id":"JewelPoisonDuration","roll":9}
        ]}}});
        for set in [1, 2] {
            w.weapon_view = set;
            w.jewels = None;
            let active = active_passives(&w, &route, Some(&graph)).unwrap();
            let hit = |w: &Workspace| {
                crate::skills::workspace_hit_modifiers(
                    w,
                    &release,
                    &tree,
                    &active,
                    Some(&graph),
                    None,
                )
                .unwrap()
            };
            let before = hit(&w);
            let effects =
                crate::condition_report::workspace(&w, &release, "Witch", "", None).unwrap();
            w.jewels = Some(record.clone());
            let after = hit(&w);
            let report =
                crate::condition_report::workspace(&w, &release, "Witch", "", None).unwrap();
            assert!(
                (after.spell_multiplier(DamageType::Physical)
                    - before.spell_multiplier(DamageType::Physical)
                    - 0.12)
                    .abs()
                    < 1e-8
            );
            assert!(
                (after.physical_attack_multiplier() - before.physical_attack_multiplier() - 0.12)
                    .abs()
                    < 1e-8
            );
            assert_eq!(
                after.spell_multiplier(DamageType::Fire),
                before.spell_multiplier(DamageType::Fire)
            );
            let modifier = |r: &crate::condition_report::Report, c, m| {
                r.global
                    .player
                    .modifier(c, m)
                    .map_or((0., 0.), |a| (a.added, a.increased))
            };
            let p = modifier(&report, Condition::Poison, Metric::Magnitude).1
                - modifier(&effects, Condition::Poison, Metric::Magnitude).1;
            let dur = modifier(&report, Condition::Poison, Metric::Duration).1
                - modifier(&effects, Condition::Poison, Metric::Duration).1;
            let impale = modifier(&report, Condition::Impale, Metric::MaxStacks).0
                - modifier(&effects, Condition::Impale, Metric::MaxStacks).0;
            assert_eq!((p, dur, impale), (12., 9., 2.));
            assert!(
                report
                    .global
                    .minion
                    .modifier(Condition::Impale, Metric::MaxStacks)
                    .is_none()
            );
        }
    }

    #[test]
    fn time_lost_condition_mods_apply_only_to_their_exact_active_node_kind() {
        use calc::conditions::{Condition, Metric};
        let release = catalog::default_release();
        let tree = catalog::tree_for(&release, "Witch", None).unwrap();
        let graph = WeaponGraph::new(&tree, "Witch").unwrap();
        let mut w = Workspace::default();
        let route = RouteState::default();
        w.weapon_scope = Some(serde_json::json!({
            "schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
            "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
            "set1":["63545"],"set2":["41905"],
        }));
        let record = serde_json::json!({"schema":1,"catalog":catalog::DATASET,
        "socketed":{"28544":{"id":"Metadata/Items/Jewels/JewelRadiusDiamond","rarity":"Rare","mods":[
          {"id":"JewelRadiusImpaleSurpassingExtract","roll":4},
          {"id":"JewelRadiusImpaleMagnitude","roll":3},
          {"id":"JewelRadiusFreezeAmount","roll":9},
          {"id":"JewelRadiusPoisonDamage","roll":6}
        ]}}});
        for (set, small, notable) in [(1, 5, 1), (2, 4, 2)] {
            w.weapon_view = set;
            w.jewels = None;
            let before =
                crate::condition_report::workspace(&w, &release, "Witch", "", None).unwrap();
            w.jewels = Some(record.clone());
            let active = active_passives(&w, &route, Some(&graph)).unwrap();
            let effects = radius_passive_inputs(&w, &release, Some(&graph), &active, None).unwrap();
            assert!(effects.iter().all(|effect| effect.node != "28544"));
            let count = |needle: &str| {
                effects
                    .iter()
                    .flat_map(|x| &x.source.stats)
                    .filter(|s| s.as_str() == needle)
                    .count()
            };
            assert_eq!(
                count("4% Surpassing chance to extract an additional Impale"),
                notable
            );
            assert_eq!(count("3% increased Impale Magnitude"), small);
            assert_eq!(count("9% increased Freeze Buildup"), notable);
            assert_eq!(
                count("6% increased Magnitude of Poison you inflict"),
                notable
            );
            let after =
                crate::condition_report::workspace(&w, &release, "Witch", "", None).unwrap();
            let effect = |r: &crate::condition_report::Report, c, m| {
                r.global
                    .player
                    .modifier(c, m)
                    .map_or((0., 0.), |a| (a.added, a.increased))
            };
            for (cond, metric, is_added, expected) in [
                (
                    Condition::Impale,
                    Metric::ImpaleSurpassingExtractionChance,
                    true,
                    4 * notable,
                ),
                (Condition::Impale, Metric::Magnitude, false, 3 * small),
                (Condition::Freeze, Metric::Buildup, false, 9 * notable),
                (Condition::Poison, Metric::Magnitude, false, 6 * notable),
            ] {
                let b = effect(&before, cond, metric);
                let a = effect(&after, cond, metric);
                let actual = if is_added { a.0 - b.0 } else { a.1 - b.1 };
                assert_eq!(actual, expected as f64, "{cond:?} {metric:?}");
            }
        }
    }

    #[test]
    fn radius_recoup_and_unique_cap_use_the_shared_sheet_for_both_sets() {
        use calc::life_recoup::{Kind, Recipient};
        let release = catalog::default_release();
        let tree = catalog::tree_for(&release, "Witch", None).unwrap();
        let graph = RouteGraph::new(&tree, "Witch").unwrap();
        let weapon_graph = WeaponGraph::new(&tree, "Witch").unwrap();
        let mut w = Workspace::default();
        let route = RouteState::default();
        w.weapon_scope = Some(
            serde_json::json!({"schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
            "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
            "set1":["63545"],"set2":["41905"]}),
        );
        let evaluate = |w: &Workspace| {
            evaluate_workspace(WorkspaceInput {
                workspace: w,
                release: &release,
                tree: &tree,
                route_graph: &graph,
                weapon_graph: Some(&weapon_graph),
                jewel_context: None,
                saved_route: &route,
                base_attributes: [7, 7, 15],
                campaign: Totals::default(),
            })
            .unwrap()
            .0
        };
        for (set, notables, small) in [(1, 1, 5), (2, 2, 4)] {
            w.weapon_view = set;
            w.jewels = None;
            let before = evaluate(&w);
            let initial = before.life_recoup.as_ref().unwrap().wearer.general_life_pct;
            w.jewels = Some(
                serde_json::json!({"schema":1,"catalog":catalog::DATASET,"socketed":{"28544":{
                    "id":"Metadata/Items/Jewels/JewelRadiusDiamond","rarity":"Rare","mods":[
                        {"id":"JewelRadiusLifeRecoup","roll":1},{"id":"JewelRadiusSpellDamage","roll":2}]
                }}}),
            );
            let after = evaluate(&w);
            let recoup = after.life_recoup.as_ref().unwrap();
            assert_eq!(
                recoup.known(Recipient::Wearer, Kind::GeneralLife),
                Some(initial + notables)
            );
            let count = recoup
                .sources
                .iter()
                .filter(|s| {
                    s.source
                        .explanation()
                        .contains("Radius jewel in socket #28544")
                })
                .count();
            assert_eq!(count, notables as usize);
            let active = active_passives(&w, &route, Some(&weapon_graph)).unwrap();
            let effects =
                radius_passive_inputs(&w, &release, Some(&weapon_graph), &active, None).unwrap();
            assert_eq!(
                effects
                    .iter()
                    .flat_map(|x| &x.source.stats)
                    .filter(|s| s.as_str() == "2% increased Spell Damage")
                    .count(),
                small
            );
            w.jewels = Some(
                serde_json::json!({"schema":1,"catalog":catalog::DATASET,"socketed":{"28544":{
                    "id":"unique:267","rarity":"Unique","mods":[
                        {"id":"UniqueJewelRadiusMaxFireResistance","roll":1},{"id":"UniqueJewelRadiusPercentIntelligence","roll":3}]
                }}}),
            );
            let unique = evaluate(&w);
            assert_eq!(
                unique.max_resistance_contributions[0] - before.max_resistance_contributions[0],
                notables
            );
            assert_eq!(
                &unique.max_resistance_contributions[1..],
                &before.max_resistance_contributions[1..]
            );
            assert!(unique.attributes[2] >= before.attributes[2]);
            assert_eq!(&unique.attributes[..2], &before.attributes[..2]);
            let effects =
                radius_passive_inputs(&w, &release, Some(&weapon_graph), &active, None).unwrap();
            assert_eq!(effects.len(), notables as usize);
        }
    }

    #[test]
    fn exact_time_lost_jewel_uses_active_weapon_nodes_without_consuming_another_point() {
        let release = catalog::default_release();
        let tree = catalog::tree_for(&release, "Witch", None).unwrap();
        let graph = RouteGraph::new(&tree, "Witch").unwrap();
        let weapon_graph = WeaponGraph::new(&tree, "Witch").unwrap();
        let mut workspace = Workspace::default();
        let ordinary = RouteState::default();

        // No jewel should neither verify catalog files nor require a graph.
        assert!(
            radius_passive_inputs(
                &workspace,
                Path::new("not-a-catalog"),
                None,
                &BTreeSet::new(),
                None
            )
            .unwrap()
            .is_empty()
        );

        workspace.weapon_scope = Some(serde_json::json!({
            "schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
            "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
            "set1":["63545"],"set2":["41905"],
        }));
        let evaluate = |workspace: &Workspace| {
            evaluate_workspace(WorkspaceInput {
                workspace,
                release: &release,
                tree: &tree,
                route_graph: &graph,
                weapon_graph: Some(&weapon_graph),
                jewel_context: None,
                saved_route: &ordinary,
                base_attributes: [7, 7, 15],
                campaign: Totals::default(),
            })
            .map(|pair| pair.0)
        };
        let recorded = serde_json::json!({
            "schema": 1, "catalog": catalog::DATASET,
            "socketed": {"28544": {
                "id":"Metadata/Items/Jewels/JewelRadiusInt", "rarity":"Magic",
                "mods":[{"id":"JewelRadiusMinionDamage","roll":2}]
            }}
        });
        for (set, affected) in [(1, 5), (2, 4)] {
            workspace.weapon_view = set;
            workspace.jewels = None;
            let baseline = evaluate(&workspace).unwrap();
            workspace.jewels = Some(recorded.clone());
            let active = active_passives(&workspace, &ordinary, Some(&weapon_graph)).unwrap();
            let effects =
                radius_passive_inputs(&workspace, &release, Some(&weapon_graph), &active, None)
                    .unwrap();
            assert_eq!(effects.len(), affected);
            assert!(
                effects
                    .iter()
                    .all(|effect| effect.source.stats == ["Minions deal 2% increased Damage"])
            );
            assert_eq!(
                effects.iter().any(|effect| effect.node == "63545"),
                set == 1
            );
            assert!(!effects.iter().any(|effect| effect.node == "41905"));
            let with_jewel = evaluate(&workspace).unwrap();
            assert_eq!(
                with_jewel.minion_damage_increased - baseline.minion_damage_increased,
                2 * affected as i64
            );
            assert_eq!(
                with_jewel
                    .sources
                    .iter()
                    .filter(|s| s.contains("Radius jewel in socket #28544"))
                    .count(),
                affected
            );
        }
        workspace.jewels.as_mut().unwrap()["socketed"]["28544"]["mods"][0]["roll"] = 9.into();
        assert!(evaluate(&workspace).is_err());
    }

    #[test]
    fn time_lost_small_scaling_changes_base_and_each_added_modifier_in_both_sets() {
        let release = catalog::default_release();
        let tree = catalog::tree_for(&release, "Witch", None).unwrap();
        let graph = RouteGraph::new(&tree, "Witch").unwrap();
        let weapon_graph = WeaponGraph::new(&tree, "Witch").unwrap();
        let saved = RouteState::default();
        let mut w = Workspace::default();
        w.weapon_scope = Some(serde_json::json!({
            "schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
            "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
            "set1":["63545"],"set2":["41905"],
        }));
        let calculate = |w: &Workspace| {
            evaluate_workspace(WorkspaceInput {
                workspace: w,
                release: &release,
                tree: &tree,
                route_graph: &graph,
                weapon_graph: Some(&weapon_graph),
                jewel_context: None,
                saved_route: &saved,
                base_attributes: [7, 7, 15],
                campaign: Totals::default(),
            })
            .unwrap()
            .0
        };
        for (set, small, base_count) in [(1, 5, 2), (2, 4, 1)] {
            w.weapon_view = set;
            w.jewels = None;
            let baseline = calculate(&w).minion_damage_increased;
            for (large, effect, expected_factor, base, added) in [
                (false, true, 120, 12, 2),
                (true, false, 75, 7, 1),
                (true, true, 95, 9, 1),
            ] {
                let mut mods = vec![serde_json::json!({"id":"JewelRadiusMinionDamage","roll":2})];
                if large {
                    mods.push(serde_json::json!({"id":"JewelRadiusLargeSize","roll":300}));
                }
                if effect {
                    mods.push(serde_json::json!({"id":"JewelRadiusSmallNodeEffect","roll":20}));
                }
                w.jewels = Some(serde_json::json!({"schema":1,"catalog":catalog::DATASET,
                    "socketed":{"28544":{"id":"Metadata/Items/Jewels/JewelRadiusInt","rarity":"Rare","mods":mods}}}));
                let active = active_passives(&w, &saved, Some(&weapon_graph)).unwrap();
                let projection =
                    effective_passives(&w, &release, &tree, Some(&weapon_graph), &active, None)
                        .unwrap();
                for row in projection
                    .nodes
                    .iter()
                    .filter(|n| n.id == "3443" || n.id == "63545")
                {
                    assert_eq!(
                        row.stats,
                        [format!("Minions deal {base}% increased Damage")],
                        "{expected_factor}% set {set}"
                    );
                }
                assert_eq!(projection.jewels.len(), small as usize);
                assert!(
                    projection
                        .jewels
                        .iter()
                        .all(|j| j.source.stats
                            == [format!("Minions deal {added}% increased Damage")])
                );
                assert_eq!(
                    calculate(&w).minion_damage_increased - baseline,
                    (base - 10) * base_count + added * small
                );
            }
        }
    }

    #[test]
    fn refuses_snapshot_substitution_missing_ids_and_wrong_release() {
        let store = Store::memory().unwrap();
        let data = catalog::default_release();
        let copy = store
            .create("Snapshot", "Witch", "Infernalist", true)
            .unwrap();
        assert!(matches!(
            calculate_build(&store, &data, 0, ActiveWeaponSet::II).unwrap(),
            Calculation::Unavailable {
                saved_id: 0,
                set: ActiveWeaponSet::II,
                scope: RecordedScope::BuiltinPlan
            }
        ));
        let report = calculate_build(&store, &data, copy.id, ActiveWeaponSet::II).unwrap();
        assert_eq!(
            explain_stat(&report, Stat::MaximumLife).value,
            Err(Unavailable::RecordedScope(RecordedScope::NativeSnapshot))
        );
        assert!(matches!(
            calculate_build(&store, &data, 999, ActiveWeaponSet::I).unwrap(),
            Calculation::MissingBuild(999)
        ));
        assert!(
            calculate_build(
                &store,
                &data.join("not-a-release"),
                copy.id,
                ActiveWeaponSet::I
            )
            .is_err()
        );
    }
}
