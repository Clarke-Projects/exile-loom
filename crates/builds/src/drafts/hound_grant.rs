//! Verified class-grant editor capability. A grant is a saved link group,
//! never a cuttable main skill gem. Route changes can leave it dormant.
use super::{Catalog, Workspace};
use loadout::Compatibility;
use passives::RouteState;
use serde_json::Value;

/// Exact ordinary Infernalist grant (not a socketable gem). Derive roster
/// capacity only from allocated, class-resolved official source nodes.
pub const HOUND_GEM: &str = "Metadata/Items/Gem/SkillGemAscendancySummonInfernalHound";
pub const HOUND_NODE: &str = "17754";
pub const HOUND_GRANT_STAT: &str = "Grants Skill: <underline>{Summon Infernal Hound}";
const PACK_NODE: &str = "10694";

pub fn infernal_hound_roster(
    tree: &catalog::Tree,
    route: &RouteState,
    catalog: &Catalog<'_>,
) -> Option<u64> {
    if !route.ascendancy.contains(HOUND_NODE) {
        return None;
    }
    let grant = tree.nodes.iter().find(|n| n.id == HOUND_NODE)?;
    let raw: Value = serde_json::from_str(&grant.raw).ok()?;
    if grant.ascendancy.as_deref() != Some("Witch1")
        || raw["grantedSkill"]["baseType"] != "Summon Infernal Hound"
        || !raw["stats"]
            .as_array()?
            .iter()
            .any(|v| v.as_str() == Some(HOUND_GRANT_STAT))
    {
        return None;
    }
    let detail = catalog.skill_detail(HOUND_GEM)?;
    let effects = detail["effects"].as_array()?;
    if detail["state"] != "released"
        || effects.len() != 2
        || !effects.iter().any(|e| {
            e["id"] == "SummonInfernalHoundPlayer"
                && e["types"]
                    .as_array()
                    .is_some_and(|tags| tags.iter().any(|t| t == "HasReservation"))
        })
        || !effects
            .iter()
            .any(|e| e["id"] == "CommandInfernalHoundPlayer")
    {
        return None;
    }
    let base = calc::minions::infernal_hound_grant_roster_for(&detail)?;
    if route.ascendancy.contains(PACK_NODE) {
        let pack = tree.nodes.iter().find(|n| n.id == PACK_NODE)?;
        let raw: Value = serde_json::from_str(&pack.raw).ok()?;
        if pack.ascendancy.as_deref() != Some("Witch1")
            || raw["stats"].as_array()?.as_slice()
                != [Value::from("Summon 2 additional Infernal Hounds")]
        {
            return None;
        }
        return Some(base + 2);
    }
    Some(base)
}

#[derive(Clone, Copy, Debug)]
pub struct HoundGrant {
    capacity: u64,
}
impl HoundGrant {
    pub fn checked(
        tree: &catalog::Tree,
        class: &str,
        ascendancy: &str,
        route: &RouteState,
        catalog: &Catalog<'_>,
    ) -> Option<Self> {
        if class != "Witch" || ascendancy != "Infernalist" {
            return None;
        }
        let graph = passives::RouteGraph::with_ascendancy(tree, class, ascendancy).ok()?;
        graph.validate(route).ok()?;
        Some(Self {
            capacity: infernal_hound_roster(tree, route, catalog)?,
        })
    }
    pub fn from_saved_route(
        tree: &catalog::Tree,
        class: &str,
        ascendancy: &str,
        route: Option<&Value>,
        catalog: &Catalog<'_>,
    ) -> Option<Self> {
        let route = route
            .map(RouteState::from_json)
            .transpose()
            .ok()?
            .unwrap_or_default();
        Self::checked(tree, class, ascendancy, &route, catalog)
    }
    pub fn capacity(self) -> u64 {
        self.capacity
    }
}

pub fn is_hound(id: &str) -> bool {
    id == HOUND_GEM || id == "Metadata/Items/Gems/SkillGemAscendancySummonInfernalHound"
}
impl Workspace {
    pub fn hound_group_index(&self) -> Option<usize> {
        let mut rows = self
            .loadout
            .groups()
            .iter()
            .enumerate()
            .filter(|(_, g)| is_hound(g.gem()));
        let (index, row) = rows.next()?;
        (rows.next().is_none() && row.gem() == HOUND_GEM).then_some(index)
    }
    fn ensure_hound_group(&mut self, catalog: &Catalog<'_>) -> crate::Result<usize> {
        if let Some(i) = self.hound_group_index() {
            return Ok(i);
        }
        if self.loadout.groups().iter().any(|g| is_hound(g.gem())) {
            return Err("Ambiguous legacy Hound groups; no edits applied.".into());
        }
        let i = self.loadout.groups().len();
        self.loadout = self.loadout.set_skill_group(i, HOUND_GEM, catalog)?;
        Ok(i)
    }
    pub fn set_hound_support(
        &mut self,
        _grant: HoundGrant,
        socket: usize,
        support: Option<&str>,
        catalog: &Catalog<'_>,
    ) -> crate::Result<()> {
        if socket >= loadout::MAX_LINKS_PER_GROUP {
            return Err("Invalid grant support socket.".into());
        }
        let mut next = self.clone();
        let i = next.ensure_hound_group(catalog)?;
        let links = next.loadout.groups()[i].supports();
        next.loadout = if let Some(id) = support {
            if socket == links.len() {
                next.loadout.add_support(i, id, catalog)?
            } else {
                next.loadout.replace_support(i, socket, id, catalog)?
            }
        } else {
            let id = links.get(socket).ok_or("No support in this socket.")?;
            next.loadout.remove_support(i, id, catalog)?
        };
        if next
            .loadout
            .validate(catalog)?
            .iter()
            .any(|d| d.group == i && d.compatibility != Compatibility::Verified)
        {
            return Err("Grant support compatibility is not verified.".into());
        }
        *self = next;
        Ok(())
    }
    pub fn record_hound_count(
        &mut self,
        grant: HoundGrant,
        set: u8,
        count: Option<u16>,
        catalog: &Catalog<'_>,
    ) -> crate::Result<()> {
        if !matches!(set, 1 | 2) || count.is_some_and(|n| u64::from(n) > grant.capacity) {
            return Err("Hound count must be within the verified granted capacity for the selected weapon set.".into());
        }
        let mut next = self.clone();
        if let Some(n) = count {
            next.ensure_hound_group(catalog)?;
            next.spirit_plan.insert((set, HOUND_GEM.into()), n);
        } else {
            next.spirit_plan.remove(&(set, HOUND_GEM.into()));
        }
        *self = next;
        Ok(())
    }
}
