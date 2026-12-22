//! Topology only, deliberately independent of GTK, build storage and calculations.
mod ascendancy;
use ascendancy::AscendancyGraph;
pub mod jewels;
pub mod radius_jewels;
pub mod tree_diff;
pub mod weapon_sets;
use catalog::Tree;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Baseline 1.0 planning ceilings. Weapon specialization is not an extra
/// ordinary point pool; ascendancy is tracked separately.
pub const MAX_BUDGET: u16 = 123;
pub const MAX_ASCENDANCY_BUDGET: u16 = 8;
const LEGACY_MAX_BUDGET: u16 = 124;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Attribute {
    Strength,
    Dexterity,
    Intelligence,
}
impl Attribute {
    pub const ALL: [Self; 3] = [Self::Strength, Self::Dexterity, Self::Intelligence];
    pub fn name(self) -> &'static str {
        match self {
            Self::Strength => "Strength",
            Self::Dexterity => "Dexterity",
            Self::Intelligence => "Intelligence",
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RouteState {
    pub budget: Option<u16>,
    pub allocated: BTreeSet<String>,
    /// Allocations on the chosen ascendancy's separate graph.
    pub ascendancy: BTreeSet<String>,
    /// Explicit effect ID per allocated parent, scoped to this ascendancy.
    /// No choice is inferred from allocation, order, text, or skill name.
    pub ascendancy_variants: BTreeMap<String, u32>,
    /// Nodes the owner marked for attention without spending points — the
    /// HTML planner's `state.marks` ("Marked. No points changed."). Marks are
    /// independent of allocation: marking or refunding never removes a mark,
    /// and marks never consume budget or affect connectivity validation.
    pub marks: BTreeSet<String>,
    pub attributes: BTreeMap<String, Attribute>,
}

impl RouteState {
    pub fn to_json(&self) -> Value {
        let attrs = self
            .attributes
            .iter()
            .map(|(k, v)| (k, v.name()))
            .collect::<BTreeMap<_, _>>();
        let mut value = serde_json::json!({"budget":self.budget,"allocated":self.allocated,"marks":self.marks,"attributes":attrs});
        if !self.ascendancy.is_empty() {
            value["ascendancy"] = serde_json::json!(self.ascendancy);
        }
        if !self.ascendancy_variants.is_empty() {
            value["ascendancy_variants"] = Value::Array(
                self.ascendancy_variants
                    .iter()
                    .map(|(node, effect)| serde_json::json!({"node":node,"effect":effect}))
                    .collect(),
            );
        }
        value
    }
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v
            .as_object()
            .filter(|o| {
                (2..=6).contains(&o.len())
                    && o.keys().all(|k| {
                        matches!(
                            k.as_str(),
                            "budget"
                                | "allocated"
                                | "marks"
                                | "attributes"
                                | "ascendancy"
                                | "ascendancy_variants"
                        )
                    })
            })
            .ok_or("Malformed passive route object.")?;
        let budget = match o.get("budget") {
            Some(Value::Null) => None,
            Some(v) => Some(
                v.as_u64()
                    .filter(|n| *n <= u64::from(LEGACY_MAX_BUDGET))
                    .ok_or("Invalid passive budget.")? as u16,
            ),
            None => return Err("Missing passive budget.".into()),
        };
        let ids = o
            .get("allocated")
            .and_then(Value::as_array)
            .ok_or("Missing passive IDs.")?;
        let mut allocated = BTreeSet::new();
        for v in ids {
            let id = v
                .as_str()
                .filter(|id| id.parse::<u32>().is_ok_and(|n| n.to_string() == *id))
                .ok_or("Invalid passive ID.")?;
            if !allocated.insert(id.to_string()) {
                return Err("Repeated passive ID.".into());
            }
        }
        if ids.len() > usize::from(budget.unwrap_or(0)) {
            return Err("Passive budget exceeded.".into());
        }
        // Older drafts predate marks; an absent or null `marks` stays empty.
        let mut marks = BTreeSet::new();
        if let Some(raw) = o.get("marks").filter(|v| !v.is_null()) {
            for v in raw.as_array().ok_or("Malformed passive marks.")? {
                let id = v
                    .as_str()
                    .filter(|id| id.parse::<u32>().is_ok_and(|n| n.to_string() == *id))
                    .ok_or("Invalid passive mark.")?;
                if !marks.insert(id.to_string()) {
                    return Err("Repeated passive mark.".into());
                }
            }
        }
        let mut attributes = BTreeMap::new();
        if let Some(raw) = o.get("attributes") {
            for (id, value) in raw
                .as_object()
                .ok_or("Malformed passive attribute choices.")?
            {
                if !allocated.contains(id) {
                    return Err("Only an allocated passive can have an attribute choice.".into());
                }
                let name = value.as_str().ok_or("Invalid attribute choice.")?;
                let kind = Attribute::ALL
                    .into_iter()
                    .find(|k| k.name() == name)
                    .ok_or("Unknown attribute choice.")?;
                attributes.insert(id.to_owned(), kind);
            }
        }
        let mut ascendancy = BTreeSet::new();
        if let Some(raw) = o.get("ascendancy") {
            for v in raw.as_array().ok_or("Malformed ascendancy passive IDs.")? {
                let id = v
                    .as_str()
                    .filter(|id| id.parse::<u32>().is_ok_and(|n| n.to_string() == *id))
                    .ok_or("Invalid ascendancy passive ID.")?;
                if allocated.contains(id) || !ascendancy.insert(id.to_owned()) {
                    return Err("Repeated passive ID across or within point pools.".into());
                }
            }
        }
        let mut ascendancy_variants = BTreeMap::new();
        if let Some(raw) = o.get("ascendancy_variants") {
            for v in raw.as_array().ok_or("Malformed ascendancy choices.")? {
                let row = v
                    .as_object()
                    .filter(|o| o.len() == 2)
                    .ok_or("Malformed ascendancy choice.")?;
                let id = row
                    .get("node")
                    .and_then(Value::as_str)
                    .filter(|id| ascendancy.contains(*id))
                    .ok_or("Only an allocated ascendancy node can have a variant choice.")?;
                let effect = row
                    .get("effect")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|&n| n > 0)
                    .ok_or("Invalid ascendancy effect ID.")?;
                if ascendancy_variants.insert(id.to_owned(), effect).is_some() {
                    return Err("Repeated ascendancy variant choice.".into());
                }
            }
        }
        Ok(Self {
            budget,
            allocated,
            ascendancy,
            ascendancy_variants,
            marks,
            attributes,
        })
    }

    /// Existing 124-point drafts are readable; they cannot spend above 123.
    /// No allocations are deleted or truncated when they are reopened.
    pub fn main_budget(&self) -> Option<u16> {
        self.budget.map(|budget| budget.min(MAX_BUDGET))
    }

    pub fn contains(&self, id: &str) -> bool {
        self.allocated.contains(id) || self.ascendancy.contains(id)
    }

    pub fn all_allocated(&self) -> BTreeSet<String> {
        self.allocated.union(&self.ascendancy).cloned().collect()
    }
}

/// A candidate allocation route from the route planner: allocate `nodes` in
/// order, extending the build from `from` (the class start or an allocated
/// passive). Mirrors the HTML planner's `{ from, nodes }` route shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub from: String,
    pub nodes: Vec<String>,
}

impl Route {
    /// Point cost of the route. Every ordinarily allocatable node costs one
    /// point, so the cost is simply the number of nodes on the route.
    pub fn cost(&self) -> usize {
        self.nodes.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Start,
    Unverified,
    Blocked,
    NotAdjacent,
    Disconnect,
    NoBudget,
    Budget,
    AscendancyBudget,
    Attribute,
    AscendancyVariant,
}
impl Error {
    pub fn note(self) -> &'static str {
        match self {
            Self::Start => "This build's class start is not verified.",
            Self::Unverified => "The saved allocation is not valid on this graph.",
            Self::Blocked => "This passive is not supported by ordinary allocation.",
            Self::NotAdjacent => "Allocate an adjacent passive first.",
            Self::Disconnect => {
                "Refund branches from the outside in; this passive still connects allocated nodes."
            }
            Self::NoBudget => "Set your planned point budget first.",
            Self::Budget => "Points must fit your planning budget (123 maximum).",
            Self::AscendancyBudget => "Ascendancy points have a separate limit of 8.",
            Self::AscendancyVariant => {
                "Choose an effect belonging to this allocated ascendancy passive."
            }
            Self::Attribute => "Only an allocated generic attribute passive accepts a choice.",
        }
    }
}

pub fn class_index(class: &str) -> Option<u64> {
    [
        "Marauder",
        "Witch",
        "Ranger",
        "Duelist",
        "Shadow",
        "Templar",
        "Warrior",
        "Sorceress",
        "Huntress",
        "Mercenary",
        "Monk",
        "Druid",
    ]
    .iter()
    .position(|c| *c == class)
    .map(|i| i as u64)
}

fn flag(raw: &Value, k: &str) -> bool {
    raw.get(k)
        .is_some_and(|v| !v.is_null() && v.as_bool() != Some(false))
}
fn special(raw: &Value) -> bool {
    flag(raw, "ascendancyId") || nonstandard(raw)
}
fn nonstandard(raw: &Value) -> bool {
    [
        "isAscendancyStart",
        "isMastery",
        "isJewelSocket",
        "isBlighted",
        "unlockConstraint",
        "hideConnection",
        "isFree",
        "isMultipleChoice",
        "isMultipleChoiceOption",
        "isMultipleChoiceVariant",
        "multipleChoiceParent",
        "variantEffects",
        "grantedPassivePoints",
        "passivePointsGranted",
        "weaponPassivePointsGranted",
    ]
    .iter()
    .any(|k| flag(raw, k))
}
fn declares(from: &Value, op: &str, to: &str) -> bool {
    from[op]
        .as_array()
        .is_some_and(|v| v.iter().any(|v| v.as_str() == Some(to)))
}

pub struct RouteGraph {
    root: String,
    ordinary: BTreeMap<String, BTreeSet<String>>,
    attributes: BTreeMap<String, u16>,
    ascendancy: Option<AscendancyGraph>,
}

impl RouteGraph {
    pub fn new(data: &Tree, class: &str) -> Result<Self, Error> {
        Self::with_ascendancy(data, class, "")
    }

    /// Build the main graph plus exactly the selected ascendancy. The pinned
    /// start identifies its side graph; its link to the class start does not
    /// grant cross-domain routing or consume an ascendancy point.
    pub fn with_ascendancy(data: &Tree, class: &str, choice: &str) -> Result<Self, Error> {
        let ci = class_index(class).ok_or(Error::Start)?;
        let raw: Vec<Value> = data
            .nodes
            .iter()
            .map(|n| serde_json::from_str(&n.raw).unwrap_or_default())
            .collect();
        let roots: Vec<_> = data
            .nodes
            .iter()
            .zip(&raw)
            .filter(|(n, r)| {
                n.ascendancy.is_none()
                    && !special(r)
                    && r["classStartIndex"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|v| v.as_u64() == Some(ci)))
            })
            .map(|(n, _)| n.id.as_str())
            .collect();
        let &[root] = roots.as_slice() else {
            return Err(Error::Start);
        };
        let mut ordinary: BTreeMap<String, BTreeSet<String>> = data
            .nodes
            .iter()
            .zip(&raw)
            .filter(|(n, r)| {
                n.id == root
                    || (n.ascendancy.is_none()
                        && matches!(n.kind.as_str(), "other" | "notable" | "keystone")
                        && r["skill"].as_u64().is_some_and(|id| id.to_string() == n.id)
                        && r["in"].is_array()
                        && r["out"].is_array()
                        && !flag(r, "classStartIndex")
                        && !special(r))
            })
            .map(|(n, _)| (n.id.clone(), BTreeSet::new()))
            .collect();
        for &(ai, bi) in &data.edges {
            let Some((a, b)) = data.nodes.get(ai).zip(data.nodes.get(bi)) else {
                continue;
            };
            if a.id == b.id || !ordinary.contains_key(&a.id) || !ordinary.contains_key(&b.id) {
                continue;
            }
            // Export records both ends: out at one end, in at the other. The
            // reciprocal edge is traversable in either direction once verified.
            let (ar, br) = (&raw[ai], &raw[bi]);
            if (declares(ar, "out", &b.id) && declares(br, "in", &a.id))
                || (declares(ar, "in", &b.id) && declares(br, "out", &a.id))
            {
                ordinary.get_mut(&a.id).unwrap().insert(b.id.clone());
                ordinary.get_mut(&b.id).unwrap().insert(a.id.clone());
            }
        }
        let attributes = data
            .nodes
            .iter()
            .zip(&raw)
            .filter(|(n, r)| ordinary.contains_key(&n.id) && r["isGenericAttribute"] == true)
            .filter_map(|(n, r)| {
                let text = r["stats"][0].as_str()?;
                let amount = text
                    .strip_prefix("+")?
                    .strip_suffix(" to any [Attributes|Attribute]")?
                    .parse::<u16>()
                    .ok()?;
                (amount > 0).then(|| (n.id.clone(), amount))
            })
            .collect();
        let ascendancy = (!choice.is_empty())
            .then(|| AscendancyGraph::verified(data, &raw, class, choice))
            .transpose()?;
        Ok(Self {
            root: root.into(),
            ordinary,
            attributes,
            ascendancy,
        })
    }

    pub fn attribute_point_value(&self, id: &str) -> Option<u16> {
        self.attributes.get(id).copied()
    }
    pub fn set_attribute(
        &self,
        state: &RouteState,
        id: &str,
        choice: Option<Attribute>,
    ) -> Result<RouteState, Error> {
        self.validate(state)?;
        if !self.attributes.contains_key(id) || !state.allocated.contains(id) {
            return Err(Error::Attribute);
        }
        let mut next = state.clone();
        match choice {
            Some(k) => {
                next.attributes.insert(id.to_owned(), k);
            }
            None => {
                next.attributes.remove(id);
            }
        }
        self.validate(&next)?;
        Ok(next)
    }
    pub fn attributes(&self, state: &RouteState) -> Result<([u64; 3], usize), Error> {
        self.validate(state)?;
        let mut out = [0u64; 3];
        let mut unrecorded = 0;
        for id in &state.allocated {
            if let Some(amt) = self.attributes.get(id) {
                if let Some(choice) = state.attributes.get(id) {
                    let i = Attribute::ALL
                        .iter()
                        .position(|k| k == choice)
                        .expect("known attribute");
                    out[i] += u64::from(*amt);
                } else {
                    unrecorded += 1;
                }
            }
        }
        Ok((out, unrecorded))
    }
    pub fn root(&self) -> &str {
        &self.root
    }
    pub fn ascendancy_root(&self) -> Option<&str> {
        self.ascendancy.as_ref().map(|g| g.root.as_str())
    }

    /// Exact official effects owned by this variant parent on this graph.
    pub fn ascendancy_effect_options(&self, parent: &str) -> Option<&BTreeSet<u32>> {
        self.ascendancy.as_ref()?.variants.get(parent)
    }

    /// Verified selected effects for this graph. Missing entries mean that no
    /// choice was recorded; this is not a projection into skill or stat IDs.
    pub fn selected_ascendancy_effects<'a>(
        &self,
        state: &'a RouteState,
    ) -> Result<&'a BTreeMap<String, u32>, Error> {
        self.validate(state)?;
        Ok(&state.ascendancy_variants)
    }

    pub fn set_ascendancy_effect(
        &self,
        state: &RouteState,
        parent: &str,
        effect: Option<u32>,
    ) -> Result<RouteState, Error> {
        self.validate(state)?;
        let options = self
            .ascendancy_effect_options(parent)
            .filter(|_| state.ascendancy.contains(parent))
            .ok_or(Error::AscendancyVariant)?;
        let mut next = state.clone();
        if let Some(effect) = effect {
            if !options.contains(&effect) {
                return Err(Error::AscendancyVariant);
            }
            next.ascendancy_variants.insert(parent.to_owned(), effect);
        } else {
            next.ascendancy_variants.remove(parent);
        }
        Ok(next)
    }

    pub fn ascendancy_spent(&self, state: &RouteState) -> usize {
        self.ascendancy.as_ref().map_or(0, |g| {
            state
                .ascendancy
                .iter()
                .filter(|id| !g.free.contains(*id))
                .count()
        })
    }

    fn connected(&self, allocated: &BTreeSet<String>) -> bool {
        connected(&self.ordinary, &self.root, allocated)
    }

    /// Rebuild the validated route from a known pinned build snapshot. Never
    /// discard a node to force an imported snapshot to fit the editable graph.
    pub fn seed_snapshot(&self, rows: &Value) -> Result<RouteState, Error> {
        let mut route = RouteState {
            budget: Some(MAX_BUDGET),
            ..RouteState::default()
        };
        for row in rows.as_array().ok_or(Error::Unverified)? {
            let id = row["id"].as_str().ok_or(Error::Unverified)?;
            if self
                .ascendancy
                .as_ref()
                .is_some_and(|g| g.adjacency.contains_key(id))
            {
                if !route.ascendancy.insert(id.to_owned()) {
                    return Err(Error::Unverified);
                }
            } else {
                if !self.ordinary.contains_key(id) || !route.allocated.insert(id.to_owned()) {
                    return Err(Error::Unverified);
                }
                if let Some(amount) = self.attributes.get(id) {
                    let explicit = row.get("attribute").filter(|choice| !choice.is_null());
                    let choice = if let Some(explicit) = explicit {
                        Some(
                            Attribute::ALL
                                .into_iter()
                                .find(|attr| explicit.as_str() == Some(attr.name()))
                                .ok_or(Error::Attribute)?,
                        )
                    } else {
                        Attribute::ALL.into_iter().find(|attr| {
                            let exact = format!("+{amount} to {}", attr.name());
                            row["stats"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .any(|stat| stat.as_str() == Some(&exact))
                        })
                    };
                    if let Some(choice) = choice {
                        route.attributes.insert(id.to_owned(), choice);
                    }
                }
            }
        }
        self.validate(&route)?;
        Ok(route)
    }

    pub fn validate(&self, state: &RouteState) -> Result<(), Error> {
        if let Some(b) = state.budget {
            if b > LEGACY_MAX_BUDGET || state.allocated.len() > usize::from(b) {
                return Err(Error::Budget);
            }
        } else if !state.allocated.is_empty() {
            return Err(Error::NoBudget);
        }
        if state
            .attributes
            .keys()
            .any(|id| !state.allocated.contains(id) || !self.attributes.contains_key(id))
        {
            return Err(Error::Attribute);
        }
        if state.allocated.contains(&self.root) || !self.connected(&state.allocated) {
            return Err(Error::Unverified);
        }
        if state.ascendancy_variants.iter().any(|(id, effect)| {
            !state.ascendancy.contains(id)
                || self
                    .ascendancy_effect_options(id)
                    .is_none_or(|options| !options.contains(effect))
        }) {
            return Err(Error::AscendancyVariant);
        }
        if !state.ascendancy.is_empty() {
            let graph = self.ascendancy.as_ref().ok_or(Error::Unverified)?;
            if state.ascendancy.contains(&graph.root)
                || !connected(&graph.adjacency, &graph.root, &state.ascendancy)
            {
                return Err(Error::Unverified);
            }
            if self.ascendancy_spent(state) > usize::from(MAX_ASCENDANCY_BUDGET) {
                return Err(Error::AscendancyBudget);
            }
        }
        Ok(())
    }
    pub fn set_budget(&self, state: &RouteState, value: u16) -> Result<RouteState, Error> {
        self.validate(state)?;
        if value > MAX_BUDGET {
            return Err(Error::Budget);
        }
        let mut next = state.clone();
        next.budget = Some(value);
        self.validate(&next)?;
        Ok(next)
    }
    /// Exact allocatable node membership, excluding class and ascendancy starts.
    /// Unlike frontier, this does not depend on adjacency or current budget.
    pub fn allows(&self, id: &str) -> bool {
        (id != self.root && self.ordinary.contains_key(id))
            || self
                .ascendancy
                .as_ref()
                .is_some_and(|graph| id != graph.root && graph.adjacency.contains_key(id))
    }

    pub fn toggle(&self, state: &RouteState, id: &str) -> Result<RouteState, Error> {
        self.validate(state)?;
        if let Some(graph) = self
            .ascendancy
            .as_ref()
            .filter(|g| g.adjacency.contains_key(id))
        {
            let neighbors = graph
                .adjacency
                .get(id)
                .filter(|_| id != graph.root)
                .ok_or(Error::Blocked)?;
            let mut next = state.clone();
            if next.ascendancy.remove(id) {
                next.ascendancy_variants.remove(id);
                if !connected(&graph.adjacency, &graph.root, &next.ascendancy) {
                    return Err(Error::Disconnect);
                }
            } else {
                if !neighbors.contains(&graph.root)
                    && !neighbors.iter().any(|n| next.ascendancy.contains(n))
                {
                    return Err(Error::NotAdjacent);
                }
                if !graph.free.contains(id)
                    && self.ascendancy_spent(state) >= usize::from(MAX_ASCENDANCY_BUDGET)
                {
                    return Err(Error::AscendancyBudget);
                }
                next.ascendancy.insert(id.to_owned());
            }
            self.validate(&next)?;
            return Ok(next);
        }
        let neighbors = self
            .ordinary
            .get(id)
            .filter(|_| id != self.root)
            .ok_or(Error::Blocked)?;
        let budget = state.main_budget().ok_or(Error::NoBudget)?;
        let mut next = state.clone();
        if next.allocated.remove(id) {
            next.attributes.remove(id);
            if !self.connected(&next.allocated) {
                return Err(Error::Disconnect);
            }
        } else {
            if !neighbors.contains(&self.root)
                && !neighbors.iter().any(|n| next.allocated.contains(n))
            {
                return Err(Error::NotAdjacent);
            }
            if next.allocated.len() >= usize::from(budget) {
                return Err(Error::Budget);
            }
            next.allocated.insert(id.to_owned());
        }
        self.validate(&next)?;
        Ok(next)
    }

    /// Toggle a planning mark on `id` without spending points — the native
    /// equivalent of the HTML planner's `mark()` ("Marked <name>. No points
    /// changed."). The class start is not markable, exactly like the HTML.
    /// Marks survive refunds and never affect budget or connectivity.
    pub fn toggle_mark(&self, state: &RouteState, id: &str) -> Result<RouteState, Error> {
        self.validate(state)?;
        if id == self.root {
            return Err(Error::Start);
        }
        let mut next = state.clone();
        if !next.marks.remove(id) {
            next.marks.insert(id.to_owned());
        }
        self.validate(&next)?;
        Ok(next)
    }

    /// All adjacent unallocated nodes that are affordable in their own pool.
    pub fn allocatable_frontier(&self, state: &RouteState) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        if state
            .main_budget()
            .is_some_and(|budget| state.allocated.len() < usize::from(budget))
        {
            out.extend(frontier(&self.ordinary, &self.root, &state.allocated));
        }
        if let Some(g) = &self.ascendancy {
            let room = self.ascendancy_spent(state) < usize::from(MAX_ASCENDANCY_BUDGET);
            out.extend(
                frontier(&g.adjacency, &g.root, &state.ascendancy)
                    .filter(|id| room || g.free.contains(id)),
            );
        }
        out
    }
    /// Breadth-first shortest route (fewest points) from the owned boundary to
    /// `goal`, optionally avoiding `blocked` nodes. Returns `None` when the goal
    /// is owned, blocked, not ordinarily allocatable, or unreachable. The route's
    /// `from` is the owned node the cheapest chain steps off from.
    fn shortest_route_avoiding(
        &self,
        state: &RouteState,
        goal: &str,
        blocked: &BTreeSet<String>,
    ) -> Option<Route> {
        let (adjacency, root, allocated) = self.domain(state, goal);
        if goal == root
            || allocated.contains(goal)
            || blocked.contains(goal)
            || !adjacency.contains_key(goal)
        {
            return None;
        }
        let mut owned = allocated.clone();
        owned.insert(root.to_owned());
        // A paid node adds one point; a source-flagged free ascendancy
        // passive adds zero. A stable priority queue yields the cheapest path.
        let mut prev: BTreeMap<String, String> = BTreeMap::new();
        let mut seed_owner: BTreeMap<String, String> = BTreeMap::new();
        let mut distance: BTreeMap<String, usize> = BTreeMap::new();
        let mut queue: BTreeSet<(usize, String)> = BTreeSet::new();
        for owner in &owned {
            let Some(neighbors) = adjacency.get(owner) else {
                continue;
            };
            for nb in neighbors {
                if owned.contains(nb) || blocked.contains(nb) || distance.contains_key(nb) {
                    continue;
                }
                let cost = self.node_point_cost(nb);
                distance.insert(nb.clone(), cost);
                seed_owner.insert(nb.clone(), owner.clone());
                queue.insert((cost, nb.clone()));
            }
        }
        let mut found = false;
        while let Some((cost, node)) = queue.pop_first() {
            if node == goal {
                found = true;
                break;
            }
            let Some(neighbors) = adjacency.get(&node) else {
                continue;
            };
            for nb in neighbors {
                if owned.contains(nb) || blocked.contains(nb) {
                    continue;
                }
                let candidate = cost + self.node_point_cost(nb);
                if let Some(old_cost) = distance.get(nb) {
                    if candidate >= *old_cost {
                        continue;
                    }
                    queue.remove(&(*old_cost, nb.clone()));
                }
                distance.insert(nb.clone(), candidate);
                prev.insert(nb.clone(), node.clone());
                queue.insert((candidate, nb.clone()));
            }
        }
        if !found {
            return None;
        }
        let mut nodes = vec![goal.to_owned()];
        let mut cur = goal.to_owned();
        while let Some(pred) = prev.get(&cur) {
            nodes.push(pred.clone());
            cur = pred.clone();
        }
        nodes.reverse();
        let from = seed_owner.get(&cur)?.clone();
        Some(Route { from, nodes })
    }
    /// The shortest route (fewest points) from the current allocation to `goal`,
    /// or `None` when the goal is already owned or unreachable. This is the core
    /// of the HTML planner's "Find Routes".
    pub fn shortest_route(&self, state: &RouteState, goal: &str) -> Result<Option<Route>, Error> {
        self.validate(state)?;
        Ok(self.shortest_route_avoiding(state, goal, &BTreeSet::new()))
    }
    /// Up to `max` distinct routes to `goal`, cost-ordered (cheapest first). The
    /// shortest route comes first; alternatives are found by blocking one node of
    /// an accepted route at a time and re-searching, so every returned route is a
    /// valid, distinct allocation chain. (The HTML planner enumerates spur
    /// alternatives on a shared prefix; this keeps the same distinct,
    /// cost-ordered contract.)
    pub fn route_options(
        &self,
        state: &RouteState,
        goal: &str,
        max: usize,
    ) -> Result<Vec<Route>, Error> {
        self.validate(state)?;
        let max = max.clamp(1, 8);
        let mut accepted: Vec<Route> = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut frontier: Vec<BTreeSet<String>> = vec![BTreeSet::new()];
        while accepted.len() < max && !frontier.is_empty() {
            let blocked = frontier.remove(0);
            let Some(route) = self.shortest_route_avoiding(state, goal, &blocked) else {
                continue;
            };
            let key = route.nodes.join("\u{1}");
            if !seen.insert(key) {
                continue;
            }
            accepted.push(route.clone());
            if accepted.len() >= max {
                break;
            }
            // Branch: block each interior node (never the goal) so the next
            // search is forced to diverge somewhere along this route.
            for node in route.nodes.iter().take(route.nodes.len().saturating_sub(1)) {
                let mut b = blocked.clone();
                b.insert(node.clone());
                frontier.push(b);
            }
        }
        accepted.sort_by_key(|r| (self.route_cost(r), r.nodes.len()));
        Ok(accepted)
    }
    /// Allocate every node on `route`, in order, after re-verifying the route is
    /// still valid — each node ordinarily allocatable, unowned, and adjacent to
    /// the node before it — and affordable within the budget. This is the native
    /// equivalent of the HTML planner's `applyRoute`.
    pub fn apply_route(&self, state: &RouteState, route: &Route) -> Result<RouteState, Error> {
        self.validate(state)?;
        if route.nodes.is_empty() {
            return Ok(state.clone());
        }
        let (adjacency, root, allocated) = self.domain(state, &route.nodes[0]);
        if route.from != root && !allocated.contains(&route.from) {
            return Err(Error::NotAdjacent);
        }
        let mut next = state.clone();
        let mut parent = route.from.as_str();
        for node in &route.nodes {
            let neighbors = adjacency.get(node).ok_or(Error::Blocked)?;
            if node == root || next.contains(node) {
                return Err(Error::Unverified);
            }
            if !neighbors.contains(parent) {
                return Err(Error::NotAdjacent);
            }
            next = self.toggle(&next, node)?;
            parent = node.as_str();
        }
        Ok(next)
    }

    pub fn route_cost(&self, route: &Route) -> usize {
        route.nodes.iter().map(|id| self.node_point_cost(id)).sum()
    }

    fn node_point_cost(&self, id: &str) -> usize {
        usize::from(
            !self
                .ascendancy
                .as_ref()
                .is_some_and(|g| g.free.contains(id)),
        )
    }

    fn domain<'a>(
        &'a self,
        state: &'a RouteState,
        id: &str,
    ) -> (
        &'a BTreeMap<String, BTreeSet<String>>,
        &'a str,
        &'a BTreeSet<String>,
    ) {
        if let Some(g) = self
            .ascendancy
            .as_ref()
            .filter(|g| g.adjacency.contains_key(id))
        {
            (&g.adjacency, &g.root, &state.ascendancy)
        } else {
            (&self.ordinary, &self.root, &state.allocated)
        }
    }
}

fn connected(
    adjacency: &BTreeMap<String, BTreeSet<String>>,
    root: &str,
    allocated: &BTreeSet<String>,
) -> bool {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut queue = VecDeque::from([root]);
    while let Some(node) = queue.pop_front() {
        if let Some(neighbors) = adjacency.get(node) {
            for n in neighbors {
                if allocated.contains(n) && seen.insert(n) {
                    queue.push_back(n);
                }
            }
        }
    }
    seen.len() == allocated.len()
}

fn frontier<'a>(
    adjacency: &'a BTreeMap<String, BTreeSet<String>>,
    root: &'a str,
    allocated: &'a BTreeSet<String>,
) -> impl Iterator<Item = String> + 'a {
    adjacency
        .iter()
        .filter(move |(id, neighbors)| {
            id.as_str() != root
                && !allocated.contains(*id)
                && (neighbors.contains(root) || neighbors.iter().any(|n| allocated.contains(n)))
        })
        .map(|(id, _)| id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use catalog::Node;
    fn n(id: u32, input: &[&str], out: &[&str], flags: Value) -> Node {
        let mut v = serde_json::json!({"skill":id,"in":input,"out":out});
        v.as_object_mut()
            .unwrap()
            .extend(flags.as_object().unwrap().clone());
        Node {
            id: id.to_string(),
            name: id.to_string(),
            kind: "other".into(),
            x: 0.,
            y: 0.,
            ascendancy: None,
            raw: v.to_string(),
        }
    }
    #[test]
    fn native_state_json_fails_closed() {
        let s = RouteState {
            budget: Some(2),
            allocated: BTreeSet::from(["42".into()]),
            marks: BTreeSet::new(),
            attributes: BTreeMap::new(),
            ..RouteState::default()
        };
        assert_eq!(RouteState::from_json(&s.to_json()).unwrap(), s);
        // A draft saved before marks existed stays loadable.
        let legacy = serde_json::json!({"budget":2,"allocated":["42"]});
        assert_eq!(RouteState::from_json(&legacy).unwrap(), s);
        let marked = RouteState {
            budget: Some(2),
            allocated: BTreeSet::from(["42".into()]),
            marks: BTreeSet::from(["7".into(), "9".into()]),
            attributes: BTreeMap::new(),
            ..RouteState::default()
        };
        assert_eq!(RouteState::from_json(&marked.to_json()).unwrap(), marked);
        assert!(
            RouteState::from_json(
                &serde_json::json!({"budget":2,"allocated":["42"],"marks":["07"]})
            )
            .is_err()
        );
        assert!(
            RouteState::from_json(
                &serde_json::json!({"budget":2,"allocated":["42"],"marks":["7","7"]})
            )
            .is_err()
        );
        assert!(
            RouteState::from_json(&serde_json::json!({"budget":2,"allocated":["42","42"]}))
                .is_err()
        );
        assert!(
            RouteState::from_json(&serde_json::json!({"budget":null,"allocated":["42"]})).is_err()
        );
        assert!(RouteState::from_json(&serde_json::json!({"budget":125,"allocated":[]})).is_err());
        assert!(
            RouteState::from_json(&serde_json::json!({"budget":2,"allocated":["042"]})).is_err()
        );
    }
    #[test]
    fn pinned_demon_magus_is_an_editable_120_plus_8_route() {
        let data = catalog::tree(&catalog::default_release()).unwrap();
        let g = RouteGraph::with_ascendancy(&data, "Witch", "Infernalist").unwrap();
        let model: Value =
            serde_json::from_str(include_str!("../../../assets/preview/planned-input.json"))
                .unwrap();
        let plan = g.seed_snapshot(&model["tree"]).unwrap();
        assert_eq!(plan.main_budget(), Some(123));
        assert_eq!(plan.allocated.len(), 120);
        assert_eq!(g.ascendancy_spent(&plan), 8);
        assert_eq!(plan.all_allocated().len(), 128);
        assert_eq!(g.ascendancy_root(), Some("32699"));
        assert!(plan.ascendancy.contains("13174"));
        let refunded = g.toggle(&plan, "13174").unwrap();
        assert_eq!(refunded.allocated, plan.allocated);
        assert_eq!(g.ascendancy_spent(&refunded), 7);
        assert_eq!(g.toggle(&refunded, "13174"), Ok(plan.clone()));
        let copy = RouteState::from_json(&plan.to_json()).unwrap();
        assert_eq!(copy, plan);
        assert!(
            RouteGraph::new(&data, "Witch")
                .unwrap()
                .validate(&copy)
                .is_err()
        );
        assert!(RouteGraph::with_ascendancy(&data, "Sorceress", "Infernalist").is_err());

        let mut foreign = plan;
        foreign.ascendancy.insert("8415".into());
        assert_eq!(g.validate(&foreign), Err(Error::Unverified));
    }

    #[test]
    fn separate_ascendancy_budget_and_graph_even_without_main_budget() {
        let data = catalog::tree(&catalog::default_release()).unwrap();
        let g = RouteGraph::with_ascendancy(&data, "Witch", "Witch1").unwrap();
        let mut route = RouteState::default();
        for id in [
            "23880", "13174", "64379", "25239", "7793", "18348", "39470", "17754",
        ] {
            route = g.toggle(&route, id).unwrap();
        }
        assert!(route.allocated.is_empty());
        assert_eq!(g.ascendancy_spent(&route), 8);
        assert_eq!(g.toggle(&route, "24135"), Err(Error::AscendancyBudget));
        assert_eq!(g.toggle(&route, "23880"), Err(Error::Disconnect));
        assert!(g.allocatable_frontier(&route).is_empty());
        let target = g
            .shortest_route(&RouteState::default(), "13174")
            .unwrap()
            .unwrap();
        assert_eq!(target.from, "32699");
        assert_eq!(target.nodes, ["23880", "13174"]);
        assert_eq!(g.route_cost(&target), 2);
        let mut wrong = target;
        wrong.from = g.root().into();
        assert_eq!(
            g.apply_route(&RouteState::default(), &wrong),
            Err(Error::NotAdjacent)
        );

        let blood = RouteGraph::with_ascendancy(&data, "Witch", "Blood Mage").unwrap();
        // Source-marked free nodes never consume either point pool.
        let path = blood
            .shortest_route(&RouteState::default(), "8415")
            .unwrap()
            .unwrap();
        let next = blood.apply_route(&RouteState::default(), &path).unwrap();
        assert_eq!(blood.ascendancy_spent(&next) + 1, next.ascendancy.len());
        assert_eq!(blood.route_cost(&path), blood.ascendancy_spent(&next));
    }

    #[test]
    fn legacy_main_budget_reads_but_never_allows_124th_spend() {
        let data = catalog::tree(&catalog::default_release()).unwrap();
        let g = RouteGraph::new(&data, "Witch").unwrap();
        let old = serde_json::json!({"budget":124,"allocated":[]});
        let mut state = RouteState::from_json(&old).unwrap();
        assert_eq!(state.main_budget(), Some(123));
        assert_eq!(g.set_budget(&state, 124), Err(Error::Budget));
        for _ in 0..123 {
            let id = g.allocatable_frontier(&state).into_iter().next().unwrap();
            state = g.toggle(&state, &id).unwrap();
        }
        let target = g
            .ordinary
            .iter()
            .find(|(id, neighbors)| {
                id.as_str() != g.root()
                    && !state.contains(id)
                    && neighbors.iter().any(|n| state.contains(n))
            })
            .map(|(id, _)| id)
            .unwrap();
        assert!(g.allocatable_frontier(&state).is_empty());
        assert_eq!(g.toggle(&state, target), Err(Error::Budget));
        state.allocated.insert(target.clone()); // saved by an older release
        assert_eq!(g.validate(&state), Ok(()));
        assert!(RouteState::from_json(&state.to_json()).is_ok());
        let reduced = g.toggle(&state, target).unwrap();
        assert_eq!(reduced.allocated.len(), 123);
    }
    #[test]
    fn guarded_routes_and_refunds() {
        let table = Tree {
            class_ascendancies: Default::default(),
            nodes: vec![
                n(
                    10,
                    &[],
                    &["11", "14", "15", "16", "17", "18", "19", "20", "21"],
                    serde_json::json!({"classStartIndex":[1,7]}),
                ),
                n(11, &["10"], &["12"], serde_json::json!({})),
                n(
                    12,
                    &["11"],
                    &["13"],
                    serde_json::json!({"isGenericAttribute":true,"stats":["+5 to any [Attributes|Attribute]"]}),
                ),
                n(13, &["12"], &[], serde_json::json!({})),
                n(
                    14,
                    &["10"],
                    &[],
                    serde_json::json!({"classStartIndex":[2,8]}),
                ),
                n(15, &["10"], &[], serde_json::json!({"isMastery":true})),
                n(16, &["10"], &[], serde_json::json!({"isJewelSocket":true})),
                n(
                    17,
                    &["10"],
                    &[],
                    serde_json::json!({"unlockConstraint":{"nodes":[10]}}),
                ),
                n(
                    18,
                    &["10"],
                    &[],
                    serde_json::json!({"ascendancyId":"Witch3"}),
                ),
                n(19, &[], &[], serde_json::json!({})), // catalog edge lacks both declarations
                n(20, &["10"], &[], serde_json::json!({"hideConnection":true})),
                n(
                    21,
                    &["10"],
                    &[],
                    serde_json::json!({"isMultipleChoiceOption":true}),
                ),
            ],
            edges: vec![
                (0, 1),
                (1, 2),
                (2, 3),
                (0, 4),
                (0, 5),
                (0, 6),
                (0, 7),
                (0, 8),
                (0, 9),
                (0, 10),
                (0, 11),
            ],
        };
        let graph = RouteGraph::new(&table, "Witch").unwrap();
        assert_eq!(graph.root(), "10");
        assert_eq!(RouteGraph::new(&table, "Unknown").err(), Some(Error::Start));
        assert_eq!(
            graph.toggle(&RouteState::default(), "11"),
            Err(Error::NoBudget)
        );
        assert_eq!(
            graph.set_budget(&RouteState::default(), 125),
            Err(Error::Budget)
        );
        let state = graph.set_budget(&RouteState::default(), 2).unwrap();
        for id in ["10", "14", "15", "16", "17", "18", "20", "21"] {
            assert_eq!(graph.toggle(&state, id), Err(Error::Blocked));
        }
        for id in ["12", "19"] {
            assert_eq!(graph.toggle(&state, id), Err(Error::NotAdjacent));
        }
        let state = graph
            .toggle(&graph.toggle(&state, "11").unwrap(), "12")
            .unwrap();
        assert_eq!(graph.toggle(&state, "13"), Err(Error::Budget));
        assert_eq!(graph.toggle(&state, "11"), Err(Error::Disconnect));
        assert_eq!(graph.set_budget(&state, 1), Err(Error::Budget));
        assert_eq!(graph.attributes(&state).unwrap(), ([0, 0, 0], 1));
        assert!(
            graph
                .set_attribute(&state, "11", Some(Attribute::Strength))
                .is_err()
        );
        let next = graph
            .set_attribute(&state, "12", Some(Attribute::Strength))
            .unwrap();
        assert_eq!(graph.attributes(&next).unwrap(), ([5, 0, 0], 0));
        assert_eq!(next.allocated, state.allocated);
        assert!(graph.toggle(&next, "12").unwrap().attributes.is_empty());
        assert_eq!(graph.toggle(&state, "12").unwrap().allocated.len(), 1);
    }
    #[test]
    fn official_start_and_non_overriding_topology() {
        let data = catalog::tree(&catalog::default_release()).unwrap();
        for c in [
            "Witch",
            "Sorceress",
            "Ranger",
            "Huntress",
            "Warrior",
            "Mercenary",
            "Monk",
            "Druid",
        ] {
            let g = RouteGraph::new(&data, c).unwrap();
            assert!(!g.ordinary[g.root()].is_empty());
        }
        let g = RouteGraph::new(&data, "Witch").unwrap();
        assert_eq!(g.root(), "54447");
        let s = g.set_budget(&RouteState::default(), 2).unwrap();
        assert!(g.toggle(&s, "44871").is_ok());
        assert_eq!(g.toggle(&s, "23710"), Err(Error::Blocked));
        assert_eq!(g.toggle(&s, "47175"), Err(Error::Blocked));
    }

    /// A small diamond: 10 (Witch start) -> 11 -> {12, 13} -> 14. Two distinct
    /// 3-point chains reach 14, so the planner has real alternatives to find.
    fn diamond() -> Tree {
        Tree {
            class_ascendancies: Default::default(),
            nodes: vec![
                n(
                    10,
                    &[],
                    &["11"],
                    serde_json::json!({"classStartIndex": [1, 7]}),
                ),
                n(11, &["10"], &["12", "13"], serde_json::json!({})),
                n(12, &["11"], &["14"], serde_json::json!({})),
                n(13, &["11"], &["14"], serde_json::json!({})),
                n(14, &["12", "13"], &[], serde_json::json!({})),
            ],
            edges: vec![(0, 1), (1, 2), (1, 3), (2, 4), (3, 4)],
        }
    }
    /// Every node the frontier reports must actually be togg-allocatable, and
    /// the frontier must freeze at the budget.
    #[test]
    fn frontier_matches_toggle_affordability() {
        let graph = RouteGraph::new(&diamond(), "Witch").unwrap();
        let empty = RouteState::default();
        assert!(
            graph.allocatable_frontier(&empty).is_empty(),
            "without a budget nothing is allocatable"
        );
        let state = graph.set_budget(&empty, 3).unwrap();
        // Only the start's direct neighbours are one point away.
        assert_eq!(
            graph.allocatable_frontier(&state),
            BTreeSet::from(["11".to_string()])
        );
        let s2 = graph.toggle(&state, "11").unwrap();
        // After allocating 11 the frontier grows to its neighbours, not 14.
        assert_eq!(
            graph.allocatable_frontier(&s2),
            BTreeSet::from(["12".to_string(), "13".to_string()])
        );
        // A full budget freezes the frontier.
        let full = graph.set_budget(&RouteState::default(), 0).unwrap();
        assert!(graph.allocatable_frontier(&full).is_empty());
    }
    /// Marks cost no points, survive refunds, and never touch the class start.
    #[test]
    fn marks_are_point_free_and_sticky() {
        let graph = RouteGraph::new(&diamond(), "Witch").unwrap();
        let state = graph.set_budget(&RouteState::default(), 3).unwrap();
        assert_eq!(
            graph.toggle_mark(&state, graph.root()),
            Err(Error::Start),
            "the class start is not markable, like the HTML"
        );
        let marked = graph.toggle_mark(&state, "11").unwrap();
        assert_eq!(marked.marks, BTreeSet::from(["11".to_string()]));
        assert_eq!(marked.allocated, state.allocated, "marks spend nothing");
        assert_eq!(marked.budget, state.budget);
        // Allocation and later refund both keep the mark.
        let alloc = graph.toggle(&marked, "11").unwrap();
        let refunded = graph.toggle(&alloc, "11").unwrap();
        assert_eq!(refunded.marks, marked.marks);
        let unmarked = graph.toggle_mark(&refunded, "11").unwrap();
        assert!(unmarked.marks.is_empty());
        // Marks round-trip through the saved-draft JSON.
        assert_eq!(RouteState::from_json(&marked.to_json()).unwrap(), marked);
    }
    #[test]
    fn route_planner_shortest_and_alternatives() {
        let graph = RouteGraph::new(&diamond(), "Witch").unwrap();
        assert_eq!(graph.root(), "10");
        let state = graph.set_budget(&RouteState::default(), 6).unwrap();
        let options = graph.route_options(&state, "14", 5).unwrap();
        assert!(
            options.len() >= 2,
            "expected distinct alternatives, got {options:?}"
        );
        assert_eq!(options[0].cost(), 3);
        assert_eq!(options[0].from, "10");
        assert_eq!(options[0].nodes.last().unwrap(), "14");
        let costs: Vec<usize> = options.iter().map(|r| r.cost()).collect();
        let mut sorted = costs.clone();
        sorted.sort();
        assert_eq!(costs, sorted, "options must be cost-ordered");
        let chains: Vec<&Vec<String>> = options.iter().map(|r| &r.nodes).collect();
        let unique = {
            let mut c = chains.clone();
            c.sort();
            c.dedup();
            c.len()
        };
        assert_eq!(unique, chains.len(), "routes must be distinct");
        assert!(options.iter().all(|r| r.nodes.last().unwrap() == "14"));
    }
    #[test]
    fn route_planner_apply_and_budget() {
        let graph = RouteGraph::new(&diamond(), "Witch").unwrap();
        let state = graph.set_budget(&RouteState::default(), 6).unwrap();
        let route = graph.shortest_route(&state, "14").unwrap().unwrap();
        assert_eq!(
            route.nodes,
            vec!["11".to_string(), "12".into(), "14".into()]
        );
        let next = graph.apply_route(&state, &route).unwrap();
        assert_eq!(next.allocated.len(), 3);
        assert!(graph.validate(&next).is_ok());
        // A budget too small for the whole route is rejected up front.
        let tight = graph.set_budget(&RouteState::default(), 2).unwrap();
        assert_eq!(graph.apply_route(&tight, &route), Err(Error::Budget));
        // A route that does not step off an owned node is rejected.
        let bogus = Route {
            from: "999".to_string(),
            nodes: route.nodes.clone(),
        };
        assert_eq!(graph.apply_route(&state, &bogus), Err(Error::NotAdjacent));
    }
    #[test]
    fn route_planner_refuses_owned_root_and_unreachable() {
        let graph = RouteGraph::new(&diamond(), "Witch").unwrap();
        let state = graph.set_budget(&RouteState::default(), 6).unwrap();
        // The class start is not allocatable, and an unknown id is unreachable.
        assert_eq!(graph.shortest_route(&state, "10").unwrap(), None);
        assert_eq!(graph.shortest_route(&state, "999").unwrap(), None);
        // After allocating 11, the next hop to 14 starts from 11.
        let s2 = graph.toggle(&state, "11").unwrap();
        let r = graph.shortest_route(&s2, "14").unwrap().unwrap();
        assert_eq!(r.from, "11");
        assert_eq!(r.nodes, vec!["12".to_string(), "14".into()]);
    }
    #[test]
    fn route_planner_on_official_witch_tree() {
        let data = catalog::tree(&catalog::default_release()).unwrap();
        let g = RouteGraph::new(&data, "Witch").unwrap();
        let state = g.set_budget(&RouteState::default(), 20).unwrap();
        // 44871 is a known-valid neighbour of the Witch start (54447).
        let route = g.shortest_route(&state, "44871").unwrap().unwrap();
        assert_eq!(route.from, g.root());
        assert_eq!(route.nodes.last().unwrap(), "44871");
        // Every hop is a real ordinary adjacency and the chain is contiguous.
        let mut prev = route.from.clone();
        for node in &route.nodes {
            assert!(
                g.ordinary[&prev].contains(node),
                "{prev} -> {node} not adjacent"
            );
            prev = node.clone();
        }
        // Applying it stays valid and spends exactly one point per node.
        let next = g.apply_route(&state, &route).unwrap();
        assert_eq!(next.allocated.len(), route.nodes.len());
        assert!(g.validate(&next).is_ok());
        // route_options is cost-ordered and every option reaches the goal.
        let options = g.route_options(&state, "44871", 3).unwrap();
        assert!(!options.is_empty());
        assert!(options.windows(2).all(|w| w[0].cost() <= w[1].cost()));
        assert!(options.iter().all(|r| r.nodes.last().unwrap() == "44871"));
    }
    #[test]
    fn route_planner_multihop_on_official_tree() {
        let data = catalog::tree(&catalog::default_release()).unwrap();
        let g = RouteGraph::new(&data, "Witch").unwrap();
        let state = g.set_budget(&RouteState::default(), 40).unwrap();
        // BFS from the start over the ordinary graph to locate a real node six
        // hops out — a multi-hop target on the live 4.9k-node tree, not a toy.
        let mut dist: BTreeMap<String, usize> = BTreeMap::new();
        let mut queue: VecDeque<String> = VecDeque::from([g.root().to_string()]);
        dist.insert(g.root().to_string(), 0);
        while let Some(node) = queue.pop_front() {
            let d = dist[&node];
            if let Some(neighbours) = g.ordinary.get(&node) {
                for nb in neighbours {
                    if !dist.contains_key(nb) {
                        dist.insert(nb.clone(), d + 1);
                        queue.push_back(nb.clone());
                    }
                }
            }
        }
        let goal = dist
            .iter()
            .find(|(_, d)| **d == 6)
            .map(|(id, _)| id.clone())
            .expect("the Witch tree should have a node six hops out");
        let route = g.shortest_route(&state, &goal).unwrap().unwrap();
        // The shortest route spends exactly the BFS distance in points.
        assert_eq!(route.nodes.len(), 6, "route to {goal} should cost 6 points");
        assert_eq!(route.from, g.root());
        assert_eq!(route.nodes.last().unwrap(), &goal);
        // A contiguous, adjacent chain on the real graph.
        let mut prev = route.from.clone();
        for node in &route.nodes {
            assert!(
                g.ordinary[&prev].contains(node),
                "{prev} -> {node} not adjacent"
            );
            prev = node.clone();
        }
        let next = g.apply_route(&state, &route).unwrap();
        assert_eq!(next.allocated.len(), 6);
        assert!(g.validate(&next).is_ok());
    }
}
