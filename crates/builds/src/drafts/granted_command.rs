//! Versioned class-granted command ownership. A checked command does not
//! consume a main skill slot and never implies an extra summoned minion.
use super::{Catalog, Workspace};
use loadout::Compatibility;
use passives::{RouteGraph, RouteState};
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct GrantedCommand {
    gem: String,
    owner_gem: String,
    node: String,
    owner_node: String,
    tooltip_no_spirit: bool,
    grant_line: String,
}
fn exact_node(tree: &catalog::Tree, id: &str, asc: &str, label: &str) -> Option<Value> {
    let mut nodes = tree.nodes.iter().filter(|n| n.id == id);
    let node = nodes.next()?;
    if nodes.next().is_some() || node.ascendancy.as_deref() != Some(asc) {
        return None;
    }
    let raw: Value = serde_json::from_str(&node.raw).ok()?;
    // Not name-based lookup: the immutable catalog already proves the exact
    // raw grant ID. Confirm the selected official node still presents it.
    let line = format!("Grants Skill: <underline>{{{label}}}");
    (raw["skill"].as_u64()?.to_string() == id
        && raw["grantedSkill"]["baseType"] == label
        && raw["stats"].as_array()?.iter().any(|v| v == &line))
    .then_some(raw)
}
impl GrantedCommand {
    pub fn checked(
        tree: &catalog::Tree,
        class: &str,
        ascendancy: &str,
        route: &RouteState,
        catalog: &Catalog<'_>,
        gem: &str,
    ) -> Option<Self> {
        let graph = RouteGraph::with_ascendancy(tree, class, ascendancy).ok()?;
        graph.validate(route).ok()?;
        Self::checked_allocated(tree, route, catalog, gem)
    }

    fn checked_allocated(
        tree: &catalog::Tree,
        route: &RouteState,
        catalog: &Catalog<'_>,
        gem: &str,
    ) -> Option<Self> {
        let detail = catalog.skill_detail(gem)?;
        let row = &detail["sourceGrantedCommand"];
        if detail["state"] != "released"
            || row["schema"] != 1
            || catalog.socketable_skill(gem).is_some()
        {
            return None;
        }
        let node = row["node"].as_str()?;
        let owner_node = row["ownerNode"].as_str()?;
        let owner_gem = row["ownerGem"].as_str()?;
        let asc = row["ascendancy"].as_str()?;
        if !route.ascendancy.contains(node) || !route.ascendancy.contains(owner_node) {
            return None;
        }
        let label = catalog.gem_label(gem, false)?;
        let raw_node = exact_node(tree, node, asc, &label)?;
        exact_node(tree, owner_node, asc, &catalog.gem_label(owner_gem, false)?)?;
        let tooltip_no_spirit = raw_node["grantedSkill"]["properties"]
            .as_array()
            .is_some_and(|properties| {
                !properties.is_empty()
                    && properties.iter().all(|p| {
                        p["name"].as_str().is_some_and(|n| {
                            !n.to_ascii_lowercase().contains("spirit")
                                && !n.to_ascii_lowercase().contains("reserv")
                        })
                    })
            });

        let owner = catalog.skill_detail(owner_gem)?;
        let primary = &owner["sourceGrantedCommand"];
        if owner["state"] != "released"
            || primary["schema"] != 1
            || primary["node"] != owner_node
            || primary["ownerNode"] != owner_node
            || primary["ownerGem"] != owner_gem
            || primary["offset"] != 0
            || primary["ownerGrant"] != row["ownerGrant"]
            || primary["actor"] != row["actor"]
            || primary["ascendancy"] != asc
        {
            return None;
        }
        let actor = row["actor"].as_str()?;
        let source = &owner["sourceMinionActors"]["actors"][actor];
        let offset = usize::try_from(row["offset"].as_u64()?).ok()?;
        let child = source["source"]["actions"].as_array()?.get(offset)?;
        if source["grant"] != row["ownerGrant"]
            || child != &row["actionSource"]
            || child["id"] != row["action"]
            || (gem == owner_gem) != (offset == 0)
            || (gem != owner_gem && detail.get("sourceMinionActors").is_some())
        {
            return None;
        }
        Some(Self {
            gem: gem.into(),
            owner_gem: owner_gem.into(),
            node: node.into(),
            owner_node: owner_node.into(),
            tooltip_no_spirit,
            grant_line: format!("Grants Skill: <underline>{{{label}}}"),
        })
    }

    /// One verified graph and catalog read for all allocated grants. Avoid
    /// reparsing every passive node separately for each command card.
    pub fn allocated(
        tree: &catalog::Tree,
        class: &str,
        ascendancy: &str,
        route: &RouteState,
        catalog: &Catalog<'_>,
    ) -> Vec<Self> {
        if route.ascendancy.is_empty() {
            return Vec::new();
        }
        let Ok(graph) = RouteGraph::with_ascendancy(tree, class, ascendancy) else {
            return Vec::new();
        };
        Self::allocated_on_graph(tree, &graph, route, catalog)
    }
    pub fn allocated_on_graph(
        tree: &catalog::Tree,
        graph: &RouteGraph,
        route: &RouteState,
        catalog: &Catalog<'_>,
    ) -> Vec<Self> {
        if route.ascendancy.is_empty() || graph.validate(route).is_err() {
            return Vec::new();
        }
        catalog
            .granted_command_gem_ids()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|id| Self::checked_allocated(tree, route, catalog, &id))
            .collect()
    }
    pub fn allocated_from_saved_route(
        tree: &catalog::Tree,
        class: &str,
        ascendancy: &str,
        route: Option<&Value>,
        catalog: &Catalog<'_>,
    ) -> Result<Vec<Self>, String> {
        let route = route
            .map(RouteState::from_json)
            .transpose()?
            .unwrap_or_default();
        Ok(Self::allocated(tree, class, ascendancy, &route, catalog))
    }
    pub fn gem(&self) -> &str {
        &self.gem
    }
    pub fn owner_gem(&self) -> &str {
        &self.owner_gem
    }
    pub fn node(&self) -> &str {
        &self.node
    }
    pub fn owner_node(&self) -> &str {
        &self.owner_node
    }

    pub fn recognizes_grant_line(&self, node: &str, line: &str) -> bool {
        self.node == node && self.grant_line == line
    }
    /// The current independent official tooltip lists no reservation, and
    /// every exact natural-rank action has no positive base reservation.
    /// Primary Djinn grant additionally proves the single desired actor.
    /// This does not claim that linked reservation effects are free.
    pub fn free_base_reservation(&self, catalog: &Catalog<'_>) -> bool {
        if !self.tooltip_no_spirit {
            return false;
        }
        let Some(detail) = catalog.skill_detail(self.gem()) else {
            return false;
        };
        let Some(max) = detail["sourceMaxLevel"]
            .as_u64()
            .filter(|n| (1..=40).contains(n))
        else {
            return false;
        };
        let source = &detail["sourceGrantedCommand"];
        (1..=max).all(|rank| {
            let Ok(skill) = calc::catalog_skill::evaluate(&detail, rank) else {
                return false;
            };
            if skill.actions.is_empty()
                || skill
                    .actions
                    .iter()
                    .any(|a| !a.has_exact_level || a.reservations.values().any(|n| *n != 0.))
            {
                return false;
            }
            let command = source["command"].as_str().unwrap_or_default();
            if !skill
                .actions
                .iter()
                .any(|a| a.id == command && a.has_type("CommandsMinions"))
            {
                return false;
            }
            if self.gem == self.owner_gem {
                let owner = source["ownerGrant"].as_str().unwrap_or_default();
                let mut summons = skill.actions.iter().filter(|a| {
                    a.id == owner
                        && a.has_type("CreatesMinion")
                        && (a.has_type("ReserveInAllSets")
                            || (source["hit"]["component"]["schema"] == 1
                                && a.has_type("HasReservation")
                                && a.has_type("Persistent")
                                && a.has_type("MinionsAreUndamagable")))
                });
                let Some(summon) = summons.next() else {
                    return false;
                };
                let mut parts = summon
                    .components
                    .iter()
                    .filter(|c| c.source_stat_set_id.as_deref() == Some(owner));
                let Some(part) = parts.next() else {
                    return false;
                };
                summons.next().is_none()
                    && parts.next().is_none()
                    && part.source_stats.get("skill_desired_amount_override") == Some(&1)
            } else {
                !skill
                    .actions
                    .iter()
                    .any(|a| a.has_type("HasReservation") || a.has_type("CreatesMinion"))
            }
        })
    }

    pub fn base_rank(&self, character_level: u64, catalog: &Catalog<'_>) -> Option<u64> {
        calc::minions::current_grant_level(&catalog.skill_detail(self.gem())?, character_level)
    }
    pub fn owner_base_rank(&self, character_level: u64, catalog: &Catalog<'_>) -> Option<u64> {
        calc::minions::current_grant_level(
            &catalog.skill_detail(self.owner_gem())?,
            character_level,
        )
    }
    pub fn group_index(&self, workspace: &Workspace) -> Result<Option<usize>, &'static str> {
        let mut rows = workspace
            .loadout
            .groups()
            .iter()
            .enumerate()
            .filter(|(_, g)| g.gem() == self.gem);
        let first = rows.next().map(|(i, _)| i);
        if rows.next().is_some() {
            return Err("Duplicate granted command groups.");
        }
        Ok(first)
    }

    /// Edit only an allocated, independently proved grant, without altering
    /// any existing gear, ordinary skill slot, or owner summon group.
    pub fn set_support(
        &self,
        workspace: &mut Workspace,
        socket: usize,
        support: Option<&str>,
        catalog: &Catalog<'_>,
    ) -> crate::Result<()> {
        if socket >= loadout::MAX_LINKS_PER_GROUP {
            return Err("Invalid grant support socket.".into());
        }
        let mut next = workspace.clone();
        let index = match self.group_index(&next)? {
            Some(i) => i,
            None if support.is_some() && socket == 0 => {
                let i = next.loadout.groups().len();
                next.loadout = next.loadout.set_skill_group(i, self.gem(), catalog)?;
                i
            }
            None => return Err("No support in this socket.".into()),
        };
        let links = next.loadout.groups()[index].supports();
        next.loadout = if let Some(id) = support {
            if socket == links.len() {
                next.loadout.add_support(index, id, catalog)?
            } else {
                next.loadout.replace_support(index, socket, id, catalog)?
            }
        } else {
            let id = links.get(socket).ok_or("No support in this socket.")?;
            next.loadout.remove_support(index, id, catalog)?
        };
        if next
            .loadout
            .validate(catalog)?
            .iter()
            .any(|d| d.group == index && d.compatibility != Compatibility::Verified)
        {
            return Err("Grant support compatibility is not verified.".into());
        }
        *workspace = next;
        Ok(())
    }
}
/// Source-backed grant IDs remain unavailable to ordinary main-slot mutation.
pub fn is_grant(id: &str, catalog: &Catalog<'_>) -> bool {
    catalog
        .skill_detail(id)
        .is_some_and(|d| d["sourceGrantedCommand"]["schema"] == 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires current v13 source fixture"]
    fn current_granted_commands_require_both_legal_nodes() {
        let release =
            std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
        catalog::verify_rule_catalog(&release).unwrap();
        let c = Catalog::new(&release);
        let class = "Sorceress";
        let asc = "Sorceress3";
        let tree = catalog::tree_for(&release, class, Some(asc)).unwrap();
        let graph = RouteGraph::with_ascendancy(&tree, class, asc).unwrap();
        let command = "Metadata/Items/Gem/SkillGemAscendancyCommandFireDjinnMeteor";
        let summon = "Metadata/Items/Gem/SkillGemAscendancySummonFireDjinn";
        let mut route = RouteState::default();
        assert!(GrantedCommand::checked(&tree, class, asc, &route, &c, command).is_none());
        let target = graph.shortest_route(&route, "34207").unwrap().unwrap();
        route = graph.apply_route(&route, &target).unwrap();
        let primary = GrantedCommand::checked(&tree, class, asc, &route, &c, summon).unwrap();
        assert_eq!(primary.base_rank(84, &c), Some(19));
        assert!(GrantedCommand::checked(&tree, class, asc, &route, &c, command).is_none());
        let target = graph.shortest_route(&route, "25683").unwrap().unwrap();
        route = graph.apply_route(&route, &target).unwrap();
        let proof = GrantedCommand::checked(&tree, class, asc, &route, &c, command).unwrap();
        assert_eq!(proof.owner_gem(), summon);
        assert_eq!(proof.base_rank(90, &c), Some(20));
        assert_eq!(proof.owner_base_rank(90, &c), Some(20));
        assert!(
            GrantedCommand::checked(&tree, "Witch", "Infernalist", &route, &c, command).is_none()
        );
        let mut forged = route.clone();
        forged.ascendancy.remove("34207");
        assert!(GrantedCommand::checked(&tree, class, asc, &forged, &c, command).is_none());
        let mut w = Workspace::default();
        assert!(w.place_skill(0, command, &c).is_err());
        assert_eq!(w.skill_slots(&c).used, 0);
        // Persisting ordinary slot changes cannot replace or mutate a grant.
        w.loadout = w.loadout.set_skill_group(0, command, &c).unwrap();
        assert!(
            w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &c)
                .is_err()
        );
        assert!(w.set_planned_gem_level(0, Some(20), &c).is_err());
        assert_eq!(w.skill_slots(&c).used, 0);
    }
}
