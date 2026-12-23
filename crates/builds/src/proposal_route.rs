//! Explicit, idempotent native route operations for reviewed MCP proposals.
//! No database writes: the caller persists only a fully validated candidate.
//! Scope mutations use the same WeaponRoutes representation as GTK.
use crate::{Result, drafts::Workspace};
use catalog::Tree;
use passives::{
    Attribute, MAX_BUDGET, Route, RouteGraph, RouteState,
    weapon_sets::{Budget, Scope, WeaponRoutes},
};
use serde_json::Value;

pub const OPS: &[&str] = &[
    "allocate_passive",
    "refund_passive",
    "allocate_passive_path",
    "set_budget",
    "set_passive_mark",
    "set_attribute",
    "set_ascendancy_variant",
    "reset_passives",
    "set_scoped_budget",
    "assign_passive_scope",
    "refund_scoped_passive",
    "set_scoped_attribute",
];

pub fn is_operation(op: &Value) -> bool {
    op["op"].as_str().is_some_and(|name| OPS.contains(&name))
}

/// The ordinary route and scoped workspace have separate revisions. The caller
/// must pin both. A scoped operation edits only workspace.weapon_scope/choices.
pub fn is_scoped(op: &Value) -> bool {
    matches!(
        op["op"].as_str(),
        Some(
            "set_scoped_budget"
                | "assign_passive_scope"
                | "refund_scoped_passive"
                | "set_scoped_attribute"
        )
    )
}

fn id(v: &Value) -> Result<&str> {
    v.as_str()
        .filter(|s| s.parse::<u32>().is_ok_and(|n| n.to_string() == *s))
        .ok_or_else(|| "Expected a canonical string passive ID.".into())
}
fn points(v: &Value) -> Result<u16> {
    v.as_u64()
        .filter(|n| *n <= u64::from(MAX_BUDGET))
        .map(|n| n as u16)
        .ok_or_else(|| format!("Expected an integer point budget (0..={MAX_BUDGET}).").into())
}
fn attribute(v: &Value) -> Result<Option<Attribute>> {
    if v.is_null() {
        return Ok(None);
    }
    Attribute::ALL
        .into_iter()
        .find(|a| v.as_str() == Some(a.name()))
        .map(Some)
        .ok_or_else(|| "Expected Strength, Dexterity, Intelligence or null.".into())
}
fn variant(v: &Value) -> Result<Option<u32>> {
    if v.is_null() {
        return Ok(None);
    }
    v.as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .map(Some)
        .ok_or_else(|| "Expected an exact integer ascendancy effect ID or null.".into())
}
fn scope(v: &Value) -> Result<Scope> {
    match v.as_str() {
        Some("shared") => Ok(Scope::Shared),
        Some("set1") => Ok(Scope::Set1),
        Some("set2") => Ok(Scope::Set2),
        _ => Err("Expected shared, set1 or set2 scope.".into()),
    }
}
fn path(op: &Value) -> Result<Route> {
    let from = id(&op["from"])?.to_owned();
    let nodes = op["nodes"]
        .as_array()
        .filter(|v| !v.is_empty() && v.len() <= usize::from(MAX_BUDGET) + 32)
        .ok_or("Expected a nonempty bounded ordered array of passive IDs.")?
        .iter()
        .map(|v| id(v).map(str::to_owned))
        .collect::<Result<Vec<_>>>()?;
    Ok(Route { from, nodes })
}

/// Strict syntactic check. Required nullable choices must be explicitly present;
/// absent fields cannot clear a selection accidentally.
pub fn parse(op: &Value) -> Result<Value> {
    let map = op.as_object().ok_or("Expected a route operation object.")?;
    let name = op["op"].as_str().ok_or("Expected route operation name.")?;
    let fields: &[&str] = match name {
        "allocate_passive" | "refund_passive" | "refund_scoped_passive" => &["node_id"],
        "allocate_passive_path" => &["from", "nodes"],
        "set_budget" => &["points"],
        "set_passive_mark" => &["node_id", "marked"],
        "set_attribute" | "set_scoped_attribute" => &["node_id", "attribute"],
        "set_ascendancy_variant" => &["node_id", "effect_id"],
        "reset_passives" => &[],
        "set_scoped_budget" => &["shared_pool", "per_set_cap"],
        "assign_passive_scope" => &["node_id", "scope"],
        _ => return Err("Unknown route operation.".into()),
    };
    if !fields.iter().all(|k| map.contains_key(*k))
        || map
            .keys()
            .any(|k| k != "op" && !fields.contains(&k.as_str()))
    {
        return Err(format!(
            "Operation {name} requires exactly the fields {}.",
            fields.join(", ")
        )
        .into());
    }
    if fields.contains(&"node_id") {
        id(&op["node_id"])?;
    }
    match name {
        "allocate_passive_path" => {
            path(op)?;
        }
        "set_budget" => {
            points(&op["points"])?;
        }
        "set_scoped_budget" => {
            if points(&op["per_set_cap"])? > points(&op["shared_pool"])? {
                return Err("The per-set cap cannot exceed the shared pool.".into());
            }
        }
        "set_passive_mark" if op["marked"].as_bool().is_none() => {
            return Err("Expected an explicit boolean marked field.".into());
        }
        "set_attribute" | "set_scoped_attribute" => {
            attribute(&op["attribute"])?;
        }
        "set_ascendancy_variant" => {
            variant(&op["effect_id"])?;
        }
        "assign_passive_scope" => {
            scope(&op["scope"])?;
        }
        _ => {}
    }
    Ok(op.clone())
}

fn graph_result<T>(r: std::result::Result<T, passives::Error>) -> Result<T> {
    r.map_err(|e| e.note().into())
}

/// Allocate or refund an exact physical node (ordinary or selected ascendancy);
/// a repeated allocation never refunds, and vice versa. Unknown or blocked nodes
/// must still fail closed, even if a refund would otherwise have no effect.
fn change(
    graph: &RouteGraph,
    state: &RouteState,
    node: &str,
    allocate: bool,
) -> Result<RouteState> {
    graph_result(graph.validate(state))?;
    if state.contains(node) == allocate {
        // Validate absent target as an exact node. Refunding an unallocated
        // node is a no-op, not an implicit allocation or route search.
        if !allocate && !graph.allows(node) {
            return Err("Unknown or class-start passive cannot be refunded.".into());
        }
        return Ok(state.clone());
    }
    graph_result(graph.toggle(state, node))
}

pub fn replay(
    op: &Value,
    state: &mut RouteState,
    workspace: &mut Workspace,
    tree: &Tree,
    class: &str,
    ascendancy: &str,
    release: &std::path::Path,
) -> Result<()> {
    parse(op)?;
    let name = op["op"].as_str().ok_or("Missing route operation name.")?;
    let graph = graph_result(RouteGraph::with_ascendancy(tree, class, ascendancy))?;
    if is_scoped(op) {
        graph_result(graph.validate(state))?;
        let graph_scoped =
            crate::drafts::scoped_weapon_graph(release, tree, class, workspace.jewels.as_ref())?;
        let current = workspace
            .weapon_scope
            .as_ref()
            .map(|v| WeaponRoutes::from_json(v, &graph_scoped))
            .transpose()?;
        let mut attributes = workspace
            .scope_attributes
            .clone()
            .unwrap_or_else(|| state.attributes.clone());
        let next = match name {
            "set_scoped_budget" => {
                let budget = Budget {
                    shared_pool: points(&op["shared_pool"])?,
                    per_set_cap: points(&op["per_set_cap"])?,
                };
                match current {
                    Some(r) => r.set_budget(budget, &graph_scoped)?,
                    None => WeaponRoutes::from_json(
                        &serde_json::json!({"schema":1,"class":class,"sharedPool":budget.shared_pool,"perSetCap":budget.per_set_cap,"shared":state.allocated,"set1":[],"set2":[]}),
                        &graph_scoped,
                    )?,
                }
            }
            _ => {
                let routes =
                    current.ok_or("Enable a scoped layout before editing scoped passives.")?;
                let node = id(&op["node_id"])?;
                match name {
                    "assign_passive_scope" => {
                        routes.assign(node, Some(scope(&op["scope"])?), &graph_scoped)?
                    }
                    "refund_scoped_passive" => {
                        if !graph_scoped.allows(node, Scope::Shared) {
                            return Err("Unknown or unsupported scoped passive.".into());
                        }
                        routes.assign(node, None, &graph_scoped)?
                    }
                    "set_scoped_attribute" => {
                        if graph.attribute_point_value(node).is_none()
                            || !Scope::ALL
                                .iter()
                                .any(|s| routes.allocated(*s).contains(node))
                        {
                            return Err("Select an allocated scoped generic attribute node.".into());
                        }
                        match attribute(&op["attribute"])? {
                            Some(a) => {
                                attributes.insert(node.to_owned(), a);
                            }
                            None => {
                                attributes.remove(node);
                            }
                        }
                        routes
                    }
                    _ => return Err("Unknown scoped operation.".into()),
                }
            }
        };
        attributes.retain(|node, _| Scope::ALL.iter().any(|s| next.allocated(*s).contains(node)));
        workspace.scope_attributes = Some(attributes);
        workspace.weapon_scope = Some(next.to_json());
        return Ok(());
    }
    if workspace.weapon_scope.is_some() {
        return Err("This build uses scoped weapon routes; use explicit scoped operations rather than editing its hidden ordinary route.".into());
    }
    let next = match name {
        "allocate_passive" | "refund_passive" => change(
            &graph,
            state,
            id(&op["node_id"])?,
            name == "allocate_passive",
        )?,
        "allocate_passive_path" => graph_result(graph.apply_route(state, &path(op)?))?,
        "set_budget" => graph_result(graph.set_budget(state, points(&op["points"])?))?,
        "set_passive_mark" => {
            let node = id(&op["node_id"])?;
            if node == graph.root()
                || Some(node) == graph.ascendancy_root()
                || !tree.nodes.iter().any(|n| n.id == node)
            {
                return Err("Unknown passive or class start cannot be marked.".into());
            }
            if state.marks.contains(node) == (op["marked"] == true) {
                state.clone()
            } else {
                graph_result(graph.toggle_mark(state, node))?
            }
        }
        "set_attribute" => graph_result(graph.set_attribute(
            state,
            id(&op["node_id"])?,
            attribute(&op["attribute"])?,
        ))?,
        "set_ascendancy_variant" => graph_result(graph.set_ascendancy_effect(
            state,
            id(&op["node_id"])?,
            variant(&op["effect_id"])?,
        ))?,
        "reset_passives" => RouteState {
            budget: state.budget,
            marks: state.marks.clone(),
            ..Default::default()
        },
        _ => return Err("Unknown route operation.".into()),
    };
    graph_result(graph.validate(&next))?;
    *state = next;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use passives::weapon_sets::WeaponGraph;
    use serde_json::json;
    fn context(class: &str, asc: &str) -> Tree {
        catalog::tree_for(&catalog::default_release(), class, Some(asc)).unwrap()
    }
    #[test]
    fn ordinary_allocate_and_refund_are_explicit_and_idempotent() {
        let tree = context("Witch", "Infernalist");
        let g = RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
        let mut state = RouteState {
            budget: Some(MAX_BUDGET),
            ..Default::default()
        };
        let mut ws = Workspace::default();
        let frontier = g.allocatable_frontier(&state);
        let node = frontier
            .iter()
            .find(|id| {
                let next = g.toggle(&state, id).unwrap();
                next.allocated.contains(*id)
            })
            .unwrap();
        {
            let mut apply = |op| {
                replay(
                    &op,
                    &mut state,
                    &mut ws,
                    &tree,
                    "Witch",
                    "Infernalist",
                    &catalog::default_release(),
                )
            };
            apply(json!({"op":"allocate_passive","node_id":node})).unwrap();
            apply(json!({"op":"allocate_passive","node_id":node})).unwrap();
            apply(json!({"op":"set_passive_mark","node_id":node,"marked":true})).unwrap();
            apply(json!({"op":"set_passive_mark","node_id":node,"marked":true})).unwrap();
        }
        assert_eq!(state.allocated.len(), 1);
        assert!(state.marks.contains(node));
        for _ in 0..2 {
            replay(
                &json!({"op":"refund_passive","node_id":node}),
                &mut state,
                &mut ws,
                &tree,
                "Witch",
                "Infernalist",
                &catalog::default_release(),
            )
            .unwrap();
        }
        assert!(state.allocated.is_empty());
        assert!(state.marks.contains(node));
        assert!(
            replay(
                &json!({"op":"refund_passive","node_id":"4294967295"}),
                &mut state,
                &mut ws,
                &tree,
                "Witch",
                "Infernalist",
                &catalog::default_release(),
            )
            .is_err()
        );
    }
    #[test]
    fn route_paths_attributes_and_variants_use_native_validation() {
        let tree = context("Ranger", "Pathfinder");
        let g = RouteGraph::with_ascendancy(&tree, "Ranger", "Pathfinder").unwrap();
        let mut state = RouteState {
            budget: Some(123),
            ..Default::default()
        };
        let mut ws = Workspace::default();
        let run = |op: Value, state: &mut RouteState, ws: &mut Workspace| {
            replay(
                &op,
                state,
                ws,
                &tree,
                "Ranger",
                "Pathfinder",
                &catalog::default_release(),
            )
        };
        let goal = tree
            .nodes
            .iter()
            .find(|n| {
                g.attribute_point_value(&n.id).is_some()
                    && g.shortest_route(&state, &n.id).unwrap().is_some()
            })
            .unwrap();
        let route = g.shortest_route(&state, &goal.id).unwrap().unwrap();
        run(
            json!({"op":"allocate_passive_path","from":route.from,"nodes":route.nodes}),
            &mut state,
            &mut ws,
        )
        .unwrap();
        run(
            json!({"op":"set_attribute","node_id":goal.id,"attribute":"Intelligence"}),
            &mut state,
            &mut ws,
        )
        .unwrap();
        assert_eq!(
            state.attributes.get(&goal.id),
            Some(&Attribute::Intelligence)
        );
        for node in ["49503", "57141"] {
            run(
                json!({"op":"allocate_passive","node_id":node}),
                &mut state,
                &mut ws,
            )
            .unwrap();
        }
        run(
            json!({"op":"set_ascendancy_variant","node_id":"57141","effect_id":56618}),
            &mut state,
            &mut ws,
        )
        .unwrap();
        assert_eq!(state.ascendancy_variants.get("57141"), Some(&56618));
        let previous = state.clone();
        assert!(
            run(
                json!({"op":"set_ascendancy_variant","node_id":"57141","effect_id":20710}),
                &mut state,
                &mut ws
            )
            .is_err()
        );
        assert_eq!(state, previous);
        assert!(run(json!({"op":"set_budget","points":0}), &mut state, &mut ws).is_err());
        run(json!({"op":"reset_passives"}), &mut state, &mut ws).unwrap();
        assert!(state.all_allocated().is_empty());
        assert!(state.ascendancy_variants.is_empty());
        assert!(state.attributes.is_empty());
        assert_eq!(state.budget, Some(123));
    }
    #[test]
    fn scoped_assignments_are_explicit_and_do_not_spend_points_in_both_sets() {
        let tree = context("Witch", "Infernalist");
        let ordinary = RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
        let scoped = WeaponGraph::new(&tree, "Witch").unwrap();
        let mut state = RouteState {
            budget: Some(123),
            ..Default::default()
        };
        let mut ws = Workspace::default();
        let node = ordinary
            .allocatable_frontier(&state)
            .into_iter()
            .find(|id| scoped.allows(id, Scope::Set1))
            .unwrap();
        let run = |op: Value, state: &mut RouteState, ws: &mut Workspace| {
            replay(
                &op,
                state,
                ws,
                &tree,
                "Witch",
                "Infernalist",
                &catalog::default_release(),
            )
        };
        run(
            json!({"op":"set_scoped_budget","shared_pool":5,"per_set_cap":2}),
            &mut state,
            &mut ws,
        )
        .unwrap();
        for _ in 0..2 {
            run(
                json!({"op":"assign_passive_scope","node_id":node,"scope":"set1"}),
                &mut state,
                &mut ws,
            )
            .unwrap();
        }
        let routes = WeaponRoutes::from_json(ws.weapon_scope.as_ref().unwrap(), &scoped).unwrap();
        assert!(routes.allocated(Scope::Set1).contains(&node));
        assert!(routes.allocated(Scope::Set2).is_empty());
        assert!(
            run(
                json!({"op":"allocate_passive","node_id":node}),
                &mut state,
                &mut ws
            )
            .is_err()
        );
        run(
            json!({"op":"assign_passive_scope","node_id":node,"scope":"set2"}),
            &mut state,
            &mut ws,
        )
        .unwrap();
        let routes = WeaponRoutes::from_json(ws.weapon_scope.as_ref().unwrap(), &scoped).unwrap();
        assert!(routes.allocated(Scope::Set2).contains(&node));
        assert!(routes.allocated(Scope::Set1).is_empty());
        run(
            json!({"op":"refund_scoped_passive","node_id":node}),
            &mut state,
            &mut ws,
        )
        .unwrap();
        run(
            json!({"op":"refund_scoped_passive","node_id":node}),
            &mut state,
            &mut ws,
        )
        .unwrap();
        let routes = WeaponRoutes::from_json(ws.weapon_scope.as_ref().unwrap(), &scoped).unwrap();
        assert!(routes.allocated(Scope::Set2).is_empty());
        assert!(state.allocated.is_empty());
    }
    #[test]
    fn strict_shapes_do_not_turn_missing_fields_into_clears() {
        assert!(parse(&json!({"op":"set_attribute","node_id":"123"})).is_err());
        assert!(parse(&json!({"op":"set_attribute","node_id":"123","attribute":null})).is_ok());
        assert!(parse(&json!({"op":"set_passive_mark","node_id":"0123","marked":true})).is_err());
        assert!(
            parse(&json!({"op":"allocate_passive","node_id":"123","attribute":"Strength"}))
                .is_err()
        );
        assert!(parse(&json!({"op":"set_budget","points":124})).is_err());
    }
}
