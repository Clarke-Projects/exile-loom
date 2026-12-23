//! Exact graph topology for native shared and weapon-specific routes.
//! This is not a class override, item bonus, jewel, or point-earning engine.
use super::{LEGACY_MAX_BUDGET, MAX_BUDGET, RouteGraph, declares, flag, special};
use catalog::Tree;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::{fmt, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Scope {
    Shared,
    Set1,
    Set2,
}
impl Scope {
    pub const ALL: [Self; 3] = [Self::Shared, Self::Set1, Self::Set2];
    fn key(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Set1 => "set1",
            Self::Set2 => "set2",
        }
    }
    fn index(self) -> usize {
        match self {
            Self::Shared => 0,
            Self::Set1 => 1,
            Self::Set2 => 2,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Set {
    I,
    II,
}
impl Set {
    pub const ALL: [Self; 2] = [Self::I, Self::II];
    pub fn scope(self) -> Scope {
        match self {
            Self::I => Scope::Set1,
            Self::II => Scope::Set2,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Budget {
    /// Ordinary maximum in each active route: shared points plus that set's points.
    pub shared_pool: u16,
    /// Separate ceiling on the number of set-only nodes in I or II.
    pub per_set_cap: u16,
}
impl Budget {
    fn validate_up_to(self, maximum: u16) -> Result<(), Error> {
        if self.shared_pool > maximum || self.per_set_cap > self.shared_pool {
            return Err(Error::BadBudget);
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidDocument,
    BadBudget,
    Graph(super::Error),
    WrongClass,
    UnknownNode(String),
    SharedOnly(String),
    DuplicateNode(String),
    PointLimit(Scope),
    Disconnected(Scope),
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use Error::*;
        match self {
            InvalidDocument => write!(f, "Invalid weapon-set draft schema."),
            BadBudget => write!(
                f,
                "The per-set cap cannot exceed the ordinary point limit ({MAX_BUDGET} maximum)."
            ),
            Graph(e) => write!(f, "{}", e.note()),
            WrongClass => write!(
                f,
                "This draft requires the same exact class graph; no class override was applied."
            ),
            UnknownNode(id) => write!(f, "Unknown, unsupported or class-start passive #{id}."),
            SharedOnly(id) => write!(f, "Passive #{id} can only be shared between weapon sets."),
            DuplicateNode(id) => write!(
                f,
                "Passive #{id} cannot be assigned to more than one scope."
            ),
            PointLimit(s) => write!(f, "{} route exceeds its point budget.", s.key()),
            Disconnected(s) => write!(
                f,
                "{} route is disconnected without borrowing another scope.",
                s.key()
            ),
        }
    }
}
impl std::error::Error for Error {}

#[derive(Clone)]
pub struct WeaponGraph {
    class: String,
    root: String,
    adjacency: Arc<BTreeMap<String, BTreeSet<String>>>,
    shared_only: Arc<BTreeSet<String>>,
    // Independently attested direct eligibility from shared socket owners.
    // These are not physical graph edges and never enter the BFS frontier.
    grants: BTreeMap<String, BTreeSet<String>>,
}
impl WeaponGraph {
    pub fn new(tree: &Tree, class: &str) -> Result<Self, Error> {
        let ordinary = RouteGraph::new(tree, class).map_err(Error::Graph)?;
        let mut adjacency = ordinary.ordinary;
        let root = ordinary.root;
        let mut shared_only = BTreeSet::new();
        let raw: Vec<Value> = tree
            .nodes
            .iter()
            .map(|n| serde_json::from_str(&n.raw).unwrap_or_default())
            .collect();
        // Scope topology may contain ordinary sockets as shared-only nodes.
        // Re-run the exact raw identity checks, lifting only the socket flag.
        for (n, r) in tree.nodes.iter().zip(&raw) {
            if (n.kind == "keystone" || flag(r, "isKeystone"))
                && n.id != root
                && adjacency.contains_key(&n.id)
            {
                shared_only.insert(n.id.clone());
            }
            if n.kind != "socket"
                || r["isJewelSocket"] != true
                || n.ascendancy.is_some()
                || flag(r, "classStartIndex")
                || !r["out"].is_array()
                || !r["in"].is_array()
                || !r["skill"].as_u64().is_some_and(|id| id.to_string() == n.id)
            {
                continue;
            }
            let mut other = r.clone();
            other.as_object_mut().unwrap().remove("isJewelSocket");
            if special(&other) {
                continue;
            }
            adjacency.entry(n.id.clone()).or_default();
            shared_only.insert(n.id.clone());
        }
        // Ordinary edges have already been checked. Add only reciprocal source
        // edges involving the additional ordinary sockets.
        for &(ai, bi) in &tree.edges {
            let Some((a, b)) = tree.nodes.get(ai).zip(tree.nodes.get(bi)) else {
                continue;
            };
            if a.id == b.id
                || !(a.kind == "socket" || b.kind == "socket")
                || !adjacency.contains_key(&a.id)
                || !adjacency.contains_key(&b.id)
            {
                continue;
            }
            let (ar, br) = (&raw[ai], &raw[bi]);
            if (declares(ar, "out", &b.id) && declares(br, "in", &a.id))
                || (declares(ar, "in", &b.id) && declares(br, "out", &a.id))
            {
                adjacency.get_mut(&a.id).unwrap().insert(b.id.clone());
                adjacency.get_mut(&b.id).unwrap().insert(a.id.clone());
            }
        }
        Ok(Self {
            class: class.into(),
            root,
            adjacency: Arc::new(adjacency),
            shared_only: Arc::new(shared_only),
            grants: BTreeMap::new(),
        })
    }
    pub fn class(&self) -> &str {
        &self.class
    }
    pub fn root(&self) -> &str {
        &self.root
    }
    pub fn allows(&self, id: &str, scope: Scope) -> bool {
        self.check_node(id, scope).is_ok()
    }
    fn check_node(&self, id: &str, scope: Scope) -> Result<(), Error> {
        if id == self.root || !self.adjacency.contains_key(id) {
            return Err(Error::UnknownNode(id.into()));
        }
        if scope != Scope::Shared && self.shared_only.contains(id) {
            return Err(Error::SharedOnly(id.into()));
        }
        Ok(())
    }
    pub(crate) fn add_grant(&mut self, socket: &str, targets: BTreeSet<String>) {
        self.grants.insert(socket.into(), targets);
    }
    fn physical_reached<'a>(&'a self, ids: &BTreeSet<&str>) -> BTreeSet<&'a str> {
        let mut seen = BTreeSet::new();
        let mut queue = VecDeque::from([self.root.as_str()]);
        while let Some(on) = queue.pop_front() {
            for next in &self.adjacency[on] {
                if ids.contains(next.as_str()) && seen.insert(next.as_str()) {
                    queue.push_back(next);
                }
            }
        }
        seen
    }
    fn connected(&self, ids: &BTreeSet<&str>) -> bool {
        let seen = self.physical_reached(ids);
        ids.iter().all(|id| {
            seen.contains(id)
                || self.grants.iter().any(|(socket, targets)| {
                    seen.contains(socket.as_str()) && targets.contains(*id)
                })
        })
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WeaponRoutes {
    class: String,
    budget: Budget,
    scopes: [BTreeSet<String>; 3],
}
impl WeaponRoutes {
    pub fn new(graph: &WeaponGraph, budget: Budget) -> Result<Self, Error> {
        budget.validate_up_to(MAX_BUDGET)?;
        Ok(Self {
            class: graph.class.clone(),
            budget,
            scopes: std::array::from_fn(|_| BTreeSet::new()),
        })
    }
    pub fn class(&self) -> &str {
        &self.class
    }
    pub fn budget(&self) -> Budget {
        self.budget
    }
    pub fn allocated(&self, scope: Scope) -> &BTreeSet<String> {
        &self.scopes[scope.index()]
    }
    pub fn active(&self, set: Set) -> BTreeSet<&str> {
        self.allocated(Scope::Shared)
            .iter()
            .chain(self.allocated(set.scope()).iter())
            .map(String::as_str)
            .collect()
    }
    pub fn set_budget(&self, budget: Budget, graph: &WeaponGraph) -> Result<Self, Error> {
        budget.validate_up_to(MAX_BUDGET)?;
        let mut next = self.clone();
        next.budget = budget;
        next.validate(graph)?;
        Ok(next)
    }
    /// Assign, move, or refund atomically; a failed change never touches input.
    pub fn assign(&self, id: &str, to: Option<Scope>, graph: &WeaponGraph) -> Result<Self, Error> {
        if self.class != graph.class {
            return Err(Error::WrongClass);
        }
        if let Some(scope) = to {
            graph.check_node(id, scope)?;
        }
        let mut next = self.clone();
        for assigned in &mut next.scopes {
            assigned.remove(id);
        }
        if let Some(scope) = to {
            next.scopes[scope.index()].insert(id.into());
        }
        next.validate(graph)?;
        for set in Set::ALL {
            if next.active(set).len() > usize::from(MAX_BUDGET)
                && next.active(set).len() > self.active(set).len()
            {
                return Err(Error::PointLimit(set.scope()));
            }
        }
        Ok(next)
    }
    pub fn toggle(&self, id: &str, scope: Scope, graph: &WeaponGraph) -> Result<Self, Error> {
        self.assign(
            id,
            (!self.allocated(scope).contains(id)).then_some(scope),
            graph,
        )
    }
    pub fn validate(&self, graph: &WeaponGraph) -> Result<(), Error> {
        if self.class != graph.class {
            return Err(Error::WrongClass);
        }
        self.budget.validate_up_to(LEGACY_MAX_BUDGET)?;
        let mut seen = BTreeSet::new();
        for scope in Scope::ALL {
            for id in self.allocated(scope) {
                graph.check_node(id, scope)?;
                if !seen.insert(id) {
                    return Err(Error::DuplicateNode(id.into()));
                }
            }
        }
        let shared = self.allocated(Scope::Shared);
        if shared.len() > usize::from(self.budget.shared_pool) {
            return Err(Error::PointLimit(Scope::Shared));
        }
        if !graph.connected(&shared.iter().map(String::as_str).collect()) {
            return Err(Error::Disconnected(Scope::Shared));
        }
        for set in Set::ALL {
            let own = self.allocated(set.scope());
            let active = self.active(set);
            if own.len() > usize::from(self.budget.per_set_cap)
                || active.len() > usize::from(self.budget.shared_pool)
            {
                return Err(Error::PointLimit(set.scope()));
            }
            if !graph.connected(&active) {
                return Err(Error::Disconnected(set.scope()));
            }
        }
        Ok(())
    }
    /// Direct eligibility from physically connected shared providers only.
    /// Returned IDs are not allocated and still consume ordinary points.
    pub fn direct_jewel_targets(&self, graph: &WeaponGraph) -> Result<BTreeSet<String>, Error> {
        if self.class != graph.class {
            return Err(Error::WrongClass);
        }
        let shared = self
            .allocated(Scope::Shared)
            .iter()
            .map(String::as_str)
            .collect();
        let physical = graph.physical_reached(&shared);
        Ok(graph
            .grants
            .iter()
            .filter(|(socket, _)| physical.contains(socket.as_str()))
            .flat_map(|(_, targets)| targets.iter().cloned())
            .filter(|id| graph.allows(id, Scope::Shared))
            .collect())
    }
    pub fn to_json(&self) -> Value {
        json!({"schema":1,"class":self.class,"sharedPool":self.budget.shared_pool,"perSetCap":self.budget.per_set_cap,
               "shared":self.scopes[0],"set1":self.scopes[1],"set2":self.scopes[2]})
    }
    pub fn from_json(v: &Value, graph: &WeaponGraph) -> Result<Self, Error> {
        if !v.as_object().is_some_and(|a| a.len() == 7) || v["schema"].as_u64() != Some(1) {
            return Err(Error::InvalidDocument);
        }
        if v["class"].as_str() != Some(graph.class()) {
            return Err(Error::WrongClass);
        }
        let points = |key: &str| {
            v[key]
                .as_u64()
                .filter(|n| *n <= u64::from(LEGACY_MAX_BUDGET))
                .map(|n| n as u16)
                .ok_or(Error::BadBudget)
        };
        let budget = Budget {
            shared_pool: points("sharedPool")?,
            per_set_cap: points("perSetCap")?,
        };
        budget.validate_up_to(LEGACY_MAX_BUDGET)?;
        let mut state = Self {
            class: graph.class.clone(),
            budget,
            scopes: std::array::from_fn(|_| BTreeSet::new()),
        };
        for scope in Scope::ALL {
            let list = v[scope.key()].as_array().ok_or(Error::InvalidDocument)?;
            if list.len() > usize::from(LEGACY_MAX_BUDGET) {
                return Err(Error::PointLimit(scope));
            }
            for id in list {
                let id = id
                    .as_str()
                    .filter(|id| {
                        id.len() <= 10 && id.parse::<u32>().is_ok_and(|n| n.to_string() == *id)
                    })
                    .ok_or(Error::InvalidDocument)?;
                if !state.scopes[scope.index()].insert(id.into()) {
                    return Err(Error::DuplicateNode(id.into()));
                }
            }
        }
        state.validate(graph)?;
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use catalog::Node;
    fn idstr<const N: usize>(v: [&str; N]) -> BTreeSet<&str> {
        v.into_iter().collect()
    }
    fn sample() -> Value {
        // Actual route exercised by the independent legacy browser suite.
        json!({"schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
            "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
            "set1":["53975"],"set2":["30346"]})
    }
    #[test]
    fn actual_legacy_route_independent_active_budgets_and_shared_socket() {
        let tree = catalog::tree(&catalog::default_release()).unwrap();
        let g = WeaponGraph::new(&tree, "Witch").unwrap();
        let s = WeaponRoutes::from_json(&sample(), &g).unwrap();
        assert_eq!(g.root(), "54447");
        assert_eq!(s.allocated(Scope::Shared).len(), 14);
        assert!(s.active(Set::I).contains("53975"));
        assert!(!s.active(Set::I).contains("30346"));
        assert!(s.active(Set::II).contains("30346"));
        assert_eq!(s.active(Set::I).len(), 15);
        assert_eq!(s.active(Set::II).len(), 15);
        assert_ne!(s.active(Set::I), s.active(Set::II));
        assert_eq!(WeaponRoutes::from_json(&s.to_json(), &g).unwrap(), s);
        assert!(g.allows("28544", Scope::Shared));
        assert_eq!(
            s.assign("28544", Some(Scope::Set1), &g),
            Err(Error::SharedOnly("28544".into()))
        );
        let two = Budget {
            shared_pool: 20,
            per_set_cap: 2,
        };
        assert_eq!(
            s.set_budget(two, &g)
                .unwrap()
                .assign("57710", Some(Scope::Set1), &g),
            Err(Error::Disconnected(Scope::Shared))
        );
        assert_eq!(
            s.assign("57710", None, &g),
            Err(Error::Disconnected(Scope::Shared))
        );
        assert_eq!(
            s.set_budget(
                Budget {
                    shared_pool: 14,
                    per_set_cap: 2
                },
                &g
            ),
            Err(Error::PointLimit(Scope::Set1))
        );
        assert_eq!(
            s.set_budget(
                Budget {
                    shared_pool: 15,
                    per_set_cap: 0
                },
                &g
            ),
            Err(Error::PointLimit(Scope::Set1))
        );
        assert!(s.assign("53975", None, &g).is_ok());
        let ordinary = RouteGraph::new(&tree, "Witch").unwrap();
        assert_eq!(
            ordinary.toggle(
                &super::super::RouteState {
                    budget: Some(1),
                    ..Default::default()
                },
                "28544"
            ),
            Err(super::super::Error::Blocked)
        );
        let other = WeaponGraph::new(&tree, "Sorceress").unwrap();
        assert_eq!(
            WeaponRoutes::from_json(&sample(), &other),
            Err(Error::WrongClass)
        );
    }
    fn node(id: u32, parent: &[&str], child: &[&str], kind: &str, flags: Value) -> Node {
        let mut r = json!({"skill":id,"in":parent,"out":child});
        r.as_object_mut()
            .unwrap()
            .extend(flags.as_object().unwrap().clone());
        Node {
            id: id.to_string(),
            x: 0.,
            y: 0.,
            name: id.to_string(),
            kind: kind.into(),
            raw: r.to_string(),
            ascendancy: None,
        }
    }
    #[test]
    fn no_cross_borrow_no_duplicates_or_special_connections() {
        let t = Tree {
            class_ascendancies: Default::default(),
            nodes: vec![
                node(
                    10,
                    &[],
                    &["11", "14", "15", "16", "17"],
                    "other",
                    json!({"classStartIndex":[1,7]}),
                ),
                node(11, &["10"], &["12"], "other", json!({})),
                node(12, &["11"], &["13"], "other", json!({})),
                node(13, &["12"], &[], "other", json!({})),
                node(14, &["10"], &[], "keystone", json!({"isKeystone":true})),
                node(
                    15,
                    &["10"],
                    &[],
                    "socket",
                    json!({"isJewelSocket":true,"unlockConstraint":{"nodes":[10]}}),
                ),
                node(16, &[], &[], "socket", json!({"isJewelSocket":true})),
                node(17, &["10"], &[], "other", json!({"classStartIndex":[2,8]})),
            ],
            edges: vec![(0, 1), (1, 2), (2, 3), (0, 4), (0, 5), (0, 6), (0, 7)],
        };
        let g = WeaponGraph::new(&t, "Witch").unwrap();
        let s = WeaponRoutes::new(
            &g,
            Budget {
                shared_pool: 5,
                per_set_cap: 3,
            },
        )
        .unwrap();
        let a = s.assign("11", Some(Scope::Shared), &g).unwrap();
        let b = a.assign("12", Some(Scope::Set1), &g).unwrap();
        assert_eq!(b.active(Set::I), idstr(["11", "12"]));
        assert_eq!(b.active(Set::II), idstr(["11"]));
        assert_eq!(
            b.assign("13", Some(Scope::Set2), &g),
            Err(Error::Disconnected(Scope::Set2))
        );
        assert_eq!(
            b.assign("13", Some(Scope::Shared), &g),
            Err(Error::Disconnected(Scope::Shared))
        );
        let c = b.assign("13", Some(Scope::Set1), &g).unwrap();
        assert_eq!(
            c.assign("12", Some(Scope::Set2), &g),
            Err(Error::Disconnected(Scope::Set1))
        );
        assert_eq!(
            c.assign("12", None, &g),
            Err(Error::Disconnected(Scope::Set1))
        );
        assert_eq!(
            c.assign("14", Some(Scope::Set2), &g),
            Err(Error::SharedOnly("14".into()))
        );
        assert!(c.assign("14", Some(Scope::Shared), &g).is_ok());
        assert_eq!(
            c.assign("15", Some(Scope::Shared), &g),
            Err(Error::UnknownNode("15".into()))
        );
        assert_eq!(
            c.assign("16", Some(Scope::Shared), &g),
            Err(Error::Disconnected(Scope::Shared))
        );
        assert_eq!(
            c.assign("17", Some(Scope::Shared), &g),
            Err(Error::UnknownNode("17".into()))
        );
        let mut duplicate = b.to_json();
        duplicate["set2"] = json!(["12"]);
        assert_eq!(
            WeaponRoutes::from_json(&duplicate, &g),
            Err(Error::DuplicateNode("12".into()))
        );
        assert_eq!(
            WeaponRoutes::new(
                &g,
                Budget {
                    shared_pool: 1,
                    per_set_cap: 2
                }
            ),
            Err(Error::BadBudget)
        );
        assert_eq!(
            WeaponRoutes::new(
                &g,
                Budget {
                    shared_pool: MAX_BUDGET + 1,
                    per_set_cap: 2
                }
            ),
            Err(Error::BadBudget)
        );
        let mut bad = b.to_json();
        bad["set2"] = json!(["012"]);
        assert_eq!(
            WeaponRoutes::from_json(&bad, &g),
            Err(Error::InvalidDocument)
        );
    }
}
