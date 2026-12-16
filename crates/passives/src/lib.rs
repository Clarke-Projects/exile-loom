//! Topology only, deliberately independent of GTK, build storage and calculations.
pub mod jewels;
pub mod tree_diff;
pub mod weapon_sets;
use catalog::Tree;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const MAX_BUDGET: u16 = 124;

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
        serde_json::json!({"budget":self.budget,"allocated":self.allocated,"marks":self.marks,"attributes":attrs})
    }
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v
            .as_object()
            .filter(|o| {
                (o.len() == 2 || o.len() == 3 || o.len() == 4)
                    && o.keys().all(|k| {
                        matches!(k.as_str(), "budget" | "allocated" | "marks" | "attributes")
                    })
            })
            .ok_or("Malformed passive route object.")?;
        let budget = match o.get("budget") {
            Some(Value::Null) => None,
            Some(v) => Some(
                v.as_u64()
                    .filter(|n| *n <= u64::from(MAX_BUDGET))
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
        Ok(Self {
            budget,
            allocated,
            marks,
            attributes,
        })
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
    Attribute,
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
            Self::Budget => "Points must fit your manually set budget (maximum 124).",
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
    [
        "isAscendancyStart",
        "ascendancyId",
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
}

impl RouteGraph {
    pub fn new(data: &Tree, class: &str) -> Result<Self, Error> {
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
        Ok(Self {
            root: root.into(),
            ordinary,
            attributes,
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
    fn connected(&self, allocated: &BTreeSet<String>) -> bool {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut queue = VecDeque::from([self.root.as_str()]);
        while let Some(node) = queue.pop_front() {
            if let Some(neighbors) = self.ordinary.get(node) {
                for n in neighbors {
                    if allocated.contains(n) && seen.insert(n) {
                        queue.push_back(n);
                    }
                }
            }
        }
        seen.len() == allocated.len()
    }
    pub fn validate(&self, state: &RouteState) -> Result<(), Error> {
        if let Some(b) = state.budget {
            if b > MAX_BUDGET || state.allocated.len() > usize::from(b) {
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
        Ok(())
    }
    pub fn set_budget(&self, state: &RouteState, value: u16) -> Result<RouteState, Error> {
        self.validate(state)?;
        let mut next = state.clone();
        next.budget = Some(value);
        self.validate(&next)?;
        Ok(next)
    }
    pub fn toggle(&self, state: &RouteState, id: &str) -> Result<RouteState, Error> {
        self.validate(state)?;
        let neighbors = self
            .ordinary
            .get(id)
            .filter(|_| id != self.root)
            .ok_or(Error::Blocked)?;
        let budget = state.budget.ok_or(Error::NoBudget)?;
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

    /// The owned boundary: the class start plus every allocated passive. Routes
    /// extend outward from here; owned nodes are never re-allocated.
    fn owned_set(&self, state: &RouteState) -> BTreeSet<String> {
        let mut owned = BTreeSet::new();
        owned.insert(self.root.clone());
        owned.extend(state.allocated.iter().cloned());
        owned
    }

    /// Nodes the owner could allocate next: ordinarily allocatable, not yet
    /// allocated, adjacent to the owned boundary and affordable within the
    /// budget. This drives the HTML planner's "CanAllocate" frame state — the
    /// renderer highlights exactly this set. Without a budget nothing is
    /// allocatable (toggle would fail with NoBudget), so the frontier is empty.
    pub fn allocatable_frontier(&self, state: &RouteState) -> BTreeSet<String> {
        let Some(budget) = state.budget else {
            return BTreeSet::new();
        };
        if state.allocated.len() >= usize::from(budget) {
            return BTreeSet::new();
        }
        let mut out = BTreeSet::new();
        for (id, neighbors) in &self.ordinary {
            if id == &self.root || state.allocated.contains(id) {
                continue;
            }
            if neighbors.contains(&self.root)
                || neighbors.iter().any(|n| state.allocated.contains(n))
            {
                out.insert(id.clone());
            }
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
        if goal == self.root
            || state.allocated.contains(goal)
            || blocked.contains(goal)
            || !self.ordinary.contains_key(goal)
        {
            return None;
        }
        let owned = self.owned_set(state);
        // `prev` chains unallocated nodes back to a seed; `seed_owner` records
        // the owned node each seed steps off from. Seeding walks the owned set in
        // sorted order so results are deterministic.
        let mut prev: BTreeMap<String, String> = BTreeMap::new();
        let mut seed_owner: BTreeMap<String, String> = BTreeMap::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut queue: VecDeque<String> = VecDeque::new();
        for owner in &owned {
            let Some(neighbours) = self.ordinary.get(owner) else {
                continue;
            };
            for nb in neighbours {
                if seen.contains(nb)
                    || owned.contains(nb)
                    || blocked.contains(nb)
                    || !self.ordinary.contains_key(nb)
                {
                    continue;
                }
                seen.insert(nb.clone());
                seed_owner.insert(nb.clone(), owner.clone());
                queue.push_back(nb.clone());
            }
        }
        while let Some(node) = queue.pop_front() {
            let Some(neighbours) = self.ordinary.get(&node) else {
                continue;
            };
            for nb in neighbours {
                if seen.contains(nb)
                    || owned.contains(nb)
                    || blocked.contains(nb)
                    || !self.ordinary.contains_key(nb)
                {
                    continue;
                }
                seen.insert(nb.clone());
                prev.insert(nb.clone(), node.clone());
                queue.push_back(nb.clone());
            }
        }
        if !seen.contains(goal) {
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
        accepted.sort_by_key(|r| (r.cost(), r.nodes.len()));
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
        if route.from != self.root && !state.allocated.contains(&route.from) {
            return Err(Error::NotAdjacent);
        }
        let budget = state.budget.ok_or(Error::NoBudget)?;
        if state.allocated.len() + route.nodes.len() > usize::from(budget) {
            return Err(Error::Budget);
        }
        let mut next = state.clone();
        let mut parent = route.from.as_str();
        for node in &route.nodes {
            let neighbours = self.ordinary.get(node).ok_or(Error::Blocked)?;
            if next.allocated.contains(node) {
                return Err(Error::Unverified);
            }
            if !neighbours.contains(parent) {
                return Err(Error::NotAdjacent);
            }
            next.allocated.insert(node.clone());
            parent = node.as_str();
        }
        self.validate(&next)?;
        Ok(next)
    }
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
    fn guarded_routes_and_refunds() {
        let table = Tree {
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
            assert!(g.ordinary[g.root()].len() >= 1);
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
